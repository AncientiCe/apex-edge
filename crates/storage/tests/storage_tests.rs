use apex_edge_clock::Timestamp;
use apex_edge_contracts::{CouponDefinition, InventoryLevel};
use apex_edge_storage::*;
use sqlx::sqlite::SqlitePoolOptions;
use uuid::Uuid;

async fn test_pool() -> sqlx::SqlitePool {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .expect("pool");
    run_migrations(&pool).await.expect("migrations");
    pool
}

#[tokio::test]
async fn storage_roundtrip_for_core_tables() {
    let pool = test_pool().await;

    let key = Uuid::new_v4();
    set_response(&pool, key, "ok")
        .await
        .expect("set idempotency");
    let got = get_response(&pool, key).await.expect("get idempotency");
    assert_eq!(got.as_deref(), Some("ok"));

    let outbox_id = Uuid::new_v4();
    insert_outbox(&pool, outbox_id, r#"{"order":"1"}"#)
        .await
        .expect("insert outbox");
    let pending = fetch_pending_outbox(&pool, 10).await.expect("fetch outbox");
    assert_eq!(pending.len(), 1);
    mark_delivered(&pool, outbox_id)
        .await
        .expect("mark delivered");
    assert!(fetch_pending_outbox(&pool, 10)
        .await
        .expect("fetch outbox after deliver")
        .is_empty());

    let order_id = Uuid::new_v4();
    let doc_id = Uuid::new_v4();
    enqueue_document(
        &pool,
        doc_id,
        "receipt",
        Some(order_id),
        None,
        Uuid::new_v4(),
        r#"{"k":"v"}"#,
    )
    .await
    .expect("enqueue doc");
    mark_generated(&pool, doc_id, "text/plain", "content")
        .await
        .expect("mark generated");
    let doc = get_document(&pool, doc_id)
        .await
        .expect("get doc")
        .expect("doc exists");
    assert_eq!(doc.status, "generated");
    assert_eq!(doc.content.as_deref(), Some("content"));
    assert_eq!(
        list_documents_for_order(&pool, order_id)
            .await
            .expect("list docs")
            .len(),
        1
    );

    set_sync_checkpoint(&pool, "catalog", 9)
        .await
        .expect("set checkpoint");
    assert_eq!(
        get_sync_checkpoint(&pool, "catalog")
            .await
            .expect("get checkpoint"),
        Some(9)
    );

    let cart_id = Uuid::new_v4();
    let store_id = Uuid::new_v4();
    let register_id = Uuid::new_v4();
    save_cart(
        &pool,
        cart_id,
        store_id,
        register_id,
        &apex_edge_contracts::CartStateKind::Itemized,
        &serde_json::json!({"line_count": 1}),
    )
    .await
    .expect("save cart");
    let loaded = load_cart(&pool, cart_id)
        .await
        .expect("load cart")
        .expect("cart row");
    assert_eq!(loaded.id, cart_id);
    assert_eq!(loaded.store_id, store_id);
}

#[tokio::test]
async fn order_ledger_roundtrips_lines_payments_and_shift_cash_totals() {
    let pool = test_pool().await;
    let store_id = Uuid::new_v4();
    let register_id = Uuid::new_v4();
    let shift_id = Uuid::new_v4();
    let order_id = Uuid::new_v4();
    let cart_id = Uuid::new_v4();
    let item_id = Uuid::new_v4();
    let line_id = Uuid::new_v4();
    let tender_id = Uuid::new_v4();
    let submission_id = Uuid::new_v4();

    insert_order_ledger_entry(
        &pool,
        &NewOrderLedgerEntry {
            order_id,
            cart_id,
            store_id,
            register_id,
            shift_id: Some(shift_id),
            subtotal_cents: 1_200,
            discount_cents: 100,
            tax_cents: 50,
            total_cents: 1_150,
            submission_id: Some(submission_id),
            lines: vec![NewOrderLineEntry {
                line_id,
                item_id,
                sku: "SKU-LEDGER".into(),
                name: "Ledger Item".into(),
                quantity: 2,
                unit_price_cents: 600,
                line_total_cents: 1_200,
                discount_cents: 100,
                tax_cents: 50,
                tax_inclusive: false,
            }],
            payments: vec![NewOrderPaymentEntry {
                tender_id,
                tender_type: "cash".into(),
                amount_cents: 1_150,
                tip_amount_cents: 150,
                external_reference: Some("cash".into()),
                provider: Some("stripe_terminal".into()),
                provider_payment_id: Some("pi_ledger_test".into()),
                entry_method: Some(apex_edge_contracts::PaymentEntryMethod::Contactless),
            }],
            fiscal_provider: Some("de_tse".into()),
            fiscal_id: Some("tse_receipt_123".into()),
            fiscal_signature: Some("sig_abc".into()),
            fiscal_qr_payload: None,
            fiscal_signed_at: None,
            fiscal_pending: false,
        },
    )
    .await
    .expect("insert order ledger entry");

    let order = fetch_order_ledger_entry(&pool, order_id)
        .await
        .expect("fetch order")
        .expect("order exists");
    assert_eq!(order.order_id, order_id);
    assert_eq!(order.shift_id, Some(shift_id));
    assert_eq!(order.lines.len(), 1);
    assert_eq!(order.lines[0].line_id, line_id);
    assert_eq!(order.payments.len(), 1);
    assert_eq!(order.payments[0].tender_type, "cash");
    assert_eq!(order.payments[0].tip_amount_cents, 150);
    assert_eq!(
        order.payments[0].provider.as_deref(),
        Some("stripe_terminal")
    );
    assert_eq!(
        order.payments[0].provider_payment_id.as_deref(),
        Some("pi_ledger_test")
    );
    assert_eq!(
        order.payments[0].entry_method,
        Some(apex_edge_contracts::PaymentEntryMethod::Contactless)
    );
    assert_eq!(order.fiscal_provider.as_deref(), Some("de_tse"));
    assert_eq!(order.fiscal_id.as_deref(), Some("tse_receipt_123"));
    assert_eq!(order.fiscal_signature.as_deref(), Some("sig_abc"));

    let by_shift = list_order_ledger_entries(&pool, store_id, Some(shift_id))
        .await
        .expect("list by shift");
    assert_eq!(by_shift.len(), 1);
    assert_eq!(by_shift[0].order_id, order_id);

    let cash_sales = cash_sales_cents_for_shift(&pool, shift_id)
        .await
        .expect("cash sales for shift");
    assert_eq!(cash_sales, 1_150);
}

/// Regression test: a payment with no `provider`/`provider_payment_id` (e.g. plain cash) must
/// round-trip as `None`, not `Some("")`. `sqlx`'s SQLite driver happily decodes a NULL TEXT
/// column into `String` as an empty string, so reading a nullable column into a `String`
/// target and only converting the error case with `.ok()` silently turns NULL into `Some("")`
/// instead of `None` on the None branch itself.
#[tokio::test]
async fn order_payment_without_provider_roundtrips_as_none_not_empty_string() {
    let pool = test_pool().await;
    let store_id = Uuid::new_v4();
    let register_id = Uuid::new_v4();
    let order_id = Uuid::new_v4();
    let cart_id = Uuid::new_v4();
    let item_id = Uuid::new_v4();
    let line_id = Uuid::new_v4();
    let tender_id = Uuid::new_v4();

    insert_order_ledger_entry(
        &pool,
        &NewOrderLedgerEntry {
            order_id,
            cart_id,
            store_id,
            register_id,
            shift_id: None,
            subtotal_cents: 500,
            discount_cents: 0,
            tax_cents: 0,
            total_cents: 500,
            submission_id: None,
            lines: vec![NewOrderLineEntry {
                line_id,
                item_id,
                sku: "SKU-CASH".into(),
                name: "Cash Item".into(),
                quantity: 1,
                unit_price_cents: 500,
                line_total_cents: 500,
                discount_cents: 0,
                tax_cents: 0,
                tax_inclusive: false,
            }],
            payments: vec![NewOrderPaymentEntry {
                tender_id,
                tender_type: "cash".into(),
                amount_cents: 500,
                tip_amount_cents: 0,
                external_reference: Some("cash".into()),
                provider: None,
                provider_payment_id: None,
                entry_method: Some(apex_edge_contracts::PaymentEntryMethod::Cash),
            }],
            fiscal_provider: None,
            fiscal_id: None,
            fiscal_signature: None,
            fiscal_qr_payload: None,
            fiscal_signed_at: None,
            fiscal_pending: false,
        },
    )
    .await
    .expect("insert order ledger entry");

    let order = fetch_order_ledger_entry(&pool, order_id)
        .await
        .expect("fetch order")
        .expect("order exists");
    assert_eq!(order.payments.len(), 1);
    assert_eq!(order.payments[0].provider, None);
    assert_eq!(order.payments[0].provider_payment_id, None);
    assert_eq!(order.fiscal_provider, None);
    assert_eq!(order.fiscal_id, None);
    assert_eq!(order.fiscal_signature, None);
}

#[tokio::test]
async fn parked_cart_and_time_clock_roundtrip() {
    let pool = test_pool().await;
    let store_id = Uuid::new_v4();
    let register_id = Uuid::new_v4();
    let cart_id = Uuid::new_v4();
    let cart_data = serde_json::json!({
        "id": cart_id,
        "state": "itemized",
        "lines": [{"sku": "SKU-1"}]
    });

    let parked = park_cart(
        &pool,
        ParkCartInput {
            cart_id,
            store_id,
            register_id,
            note: Some("customer will return"),
            cart_data: &cart_data,
            total_cents: 1_200,
            line_count: 1,
        },
    )
    .await
    .expect("park cart");
    assert_eq!(parked.total_cents, 1_200);

    let claiming_register = Uuid::new_v4();
    let outcome = claim_parked_cart(&pool, parked.parked_cart_id, claiming_register)
        .await
        .expect("claim cart");
    match outcome {
        apex_edge_storage::ClaimOutcome::Claimed {
            cart_data,
            parked_by_register,
        } => {
            assert_eq!(cart_data["id"], cart_id.to_string());
            assert_eq!(parked_by_register, register_id);
        }
        other => panic!("expected Claimed, got {other:?}"),
    }

    // A second claim by a different register must lose the race (no double-recall).
    let second = claim_parked_cart(&pool, parked.parked_cart_id, Uuid::new_v4())
        .await
        .expect("second claim");
    assert!(matches!(
        second,
        apex_edge_storage::ClaimOutcome::AlreadyClaimed
    ));

    let clocked_in = clock_in(&pool, store_id, register_id, "associate-1")
        .await
        .expect("clock in")
        .expect("no open entry yet");
    assert_eq!(clocked_in.associate_id, "associate-1");
    assert!(
        clock_in(&pool, store_id, register_id, "associate-1")
            .await
            .expect("second clock in")
            .is_none(),
        "an associate has at most one open entry"
    );

    let clocked_out = clock_out(&pool, store_id, "associate-1")
        .await
        .expect("clock out")
        .expect("open entry exists");
    assert!(clocked_out.clocked_out_at.is_some());
}

#[tokio::test]
async fn seed_demo_data_populates_enough_catalog_and_customers() {
    let pool = test_pool().await;
    let store_id = Uuid::from_u128(1);
    let summary = seed_demo_data(&pool, store_id)
        .await
        .expect("seed demo data");
    assert!(summary.categories >= 6, "expected several categories");
    assert!(summary.products >= 120, "expected large catalog");
    assert!(summary.customers >= 80, "expected many customers");

    let product_count: (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM catalog_items WHERE store_id = ?")
            .bind(store_id.to_string())
            .fetch_one(&pool)
            .await
            .expect("product count");
    assert!(product_count.0 >= 120);

    let customer_count: (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM customers WHERE store_id = ?")
            .bind(store_id.to_string())
            .fetch_one(&pool)
            .await
            .expect("customer count");
    assert!(customer_count.0 >= 80);
}

// --- Inventory / availability ---

#[tokio::test]
async fn replace_inventory_levels_updates_availability_fields() {
    let pool = test_pool().await;
    let store_id = Uuid::from_u128(1);
    let item_id = Uuid::from_u128(0xAA01);

    insert_catalog_item(
        &pool,
        item_id,
        store_id,
        "INV-001",
        "Inventory Item",
        Uuid::nil(),
        Uuid::nil(),
    )
    .await
    .expect("insert catalog item");

    let levels = vec![InventoryLevel {
        item_id,
        available_qty: 15,
        is_available: true,
        image_urls: vec!["https://img.example.com/a.jpg".into()],
        version: 1,
    }];
    replace_inventory_levels(&pool, store_id, &levels)
        .await
        .expect("replace inventory levels");

    let row = get_catalog_item(&pool, store_id, item_id)
        .await
        .expect("get catalog item")
        .expect("item exists");
    assert_eq!(row.available_qty, Some(15));
    assert_eq!(row.is_available, Some(true));
    assert_eq!(row.image_urls, vec!["https://img.example.com/a.jpg"]);
}

#[tokio::test]
async fn replace_inventory_levels_clears_previous_data_for_store() {
    let pool = test_pool().await;
    let store_id = Uuid::from_u128(2);
    let item_id = Uuid::from_u128(0xAA02);

    insert_catalog_item(
        &pool,
        item_id,
        store_id,
        "INV-002",
        "Item 2",
        Uuid::nil(),
        Uuid::nil(),
    )
    .await
    .expect("insert catalog item");

    let first = vec![InventoryLevel {
        item_id,
        available_qty: 99,
        is_available: true,
        image_urls: vec![],
        version: 1,
    }];
    replace_inventory_levels(&pool, store_id, &first)
        .await
        .expect("first replace");

    let updated = vec![InventoryLevel {
        item_id,
        available_qty: 3,
        is_available: true,
        image_urls: vec!["https://new.img/x.jpg".into()],
        version: 2,
    }];
    replace_inventory_levels(&pool, store_id, &updated)
        .await
        .expect("second replace");

    let row = get_catalog_item(&pool, store_id, item_id)
        .await
        .expect("get catalog item")
        .expect("item");
    assert_eq!(row.available_qty, Some(3));
    assert_eq!(row.image_urls, vec!["https://new.img/x.jpg"]);
}

#[tokio::test]
async fn catalog_item_is_active_flag_is_persisted_on_replace() {
    let pool = test_pool().await;
    let store_id = Uuid::from_u128(3);
    let item_id = Uuid::from_u128(0xAA03);
    let item = apex_edge_contracts::CatalogItem {
        id: item_id,
        sku: "INACTIVE-TEST".into(),
        name: "Inactive Test Item".into(),
        description: None,
        category_id: Uuid::nil(),
        tax_category_id: Uuid::nil(),
        modifiers: vec![],
        is_active: false,
        title: Some("Inactive Test Item".into()),
        brand: None,
        caption: None,
        external_identifiers: None,
        images: None,
        is_preorder: None,
        online_from: None,
        serialized_inventory: None,
        extended_attributes: None,
        variations: None,
        variation_attributes: None,
        version: 1,
    };
    replace_catalog_items(&pool, store_id, &[item])
        .await
        .expect("replace catalog items");

    let row = get_catalog_item(&pool, store_id, item_id)
        .await
        .expect("get catalog item")
        .expect("item exists");
    assert!(!row.is_active, "is_active=false should be stored");
}

// --- Latest-only sync status persistence ---

#[tokio::test]
async fn sync_status_upsert_and_read_latest_run() {
    let pool = test_pool().await;
    let started = Timestamp::now();

    upsert_latest_sync_run(&pool, "running", Some(started), None, None)
        .await
        .expect("upsert run");

    let run = get_latest_sync_run(&pool).await.expect("get latest run");
    let run = run.expect("one row");
    assert_eq!(run.state, "running");
    assert!(run.started_at.is_some());
    assert_eq!(run.finished_at, None);
    assert_eq!(run.last_error, None);

    upsert_latest_sync_run(
        &pool,
        "success",
        Some(started),
        Some(Timestamp::now()),
        None,
    )
    .await
    .expect("upsert run success");
    let run2 = get_latest_sync_run(&pool)
        .await
        .expect("get latest run")
        .unwrap();
    assert_eq!(run2.state, "success");
    assert!(run2.finished_at.is_some());
}

#[tokio::test]
async fn last_successful_sync_survives_a_later_failure() {
    let pool = test_pool().await;
    assert_eq!(
        get_last_successful_sync_at(&pool)
            .await
            .expect("query last success"),
        None
    );

    let success_at = Timestamp::now();
    record_successful_sync(&pool, success_at)
        .await
        .expect("record success");

    // A later failed run must not clobber the last-success timestamp.
    upsert_latest_sync_run(
        &pool,
        "failed",
        Some(Timestamp::now()),
        Some(Timestamp::now()),
        Some("boom"),
    )
    .await
    .expect("upsert failed run");

    let last = get_last_successful_sync_at(&pool)
        .await
        .expect("query last success")
        .expect("a success was recorded");
    assert_eq!(last.unix_seconds(), success_at.unix_seconds());
}

// --- Print templates ---

#[tokio::test]
async fn print_template_upsert_and_get_by_store_and_document_type() {
    let pool = test_pool().await;
    let store_id = Uuid::from_u128(1);
    let template_id = Uuid::from_u128(0xBB01);

    upsert_print_template(
        &pool,
        store_id,
        "customer_receipt",
        template_id,
        "<html><body>Receipt {{order_id}}</body></html>",
        1,
    )
    .await
    .expect("upsert_print_template");

    let row = get_print_template(&pool, store_id, "customer_receipt")
        .await
        .expect("get_print_template")
        .expect("template exists");
    assert_eq!(row.template_id, template_id);
    assert_eq!(row.document_type, "customer_receipt");
    assert!(row.template_body.contains("{{order_id}}"));

    // Upsert again (replace); version and body can change.
    upsert_print_template(
        &pool,
        store_id,
        "customer_receipt",
        template_id,
        "<html><body>Receipt {{order_id}} v2</body></html>",
        2,
    )
    .await
    .expect("upsert again");

    let row2 = get_print_template(&pool, store_id, "customer_receipt")
        .await
        .expect("get")
        .expect("template exists");
    assert_eq!(row2.version, 2);
    assert!(row2.template_body.contains("v2"));

    // Different document_type is separate row.
    upsert_print_template(
        &pool,
        store_id,
        "gift_receipt",
        Uuid::from_u128(0xBB02),
        "<html>Gift</html>",
        1,
    )
    .await
    .expect("upsert gift_receipt");
    let gift = get_print_template(&pool, store_id, "gift_receipt")
        .await
        .expect("get")
        .expect("gift template exists");
    assert_eq!(gift.document_type, "gift_receipt");
}

#[tokio::test]
async fn sync_status_upsert_and_read_entity_statuses() {
    let pool = test_pool().await;
    let now = Timestamp::now();

    upsert_entity_sync_status(&pool, "catalog", 100, Some(500), Some(20.0), now, "syncing")
        .await
        .expect("upsert entity");
    upsert_entity_sync_status(&pool, "price_book", 50, Some(50), Some(100.0), now, "done")
        .await
        .expect("upsert entity 2");

    let entities = get_entity_sync_statuses(&pool)
        .await
        .expect("get entity statuses");
    assert_eq!(entities.len(), 2);
    let catalog = entities.iter().find(|e| e.entity == "catalog").unwrap();
    assert_eq!(catalog.current, 100);
    assert_eq!(catalog.total, Some(500));
    assert_eq!(catalog.percent, Some(20.0));
    assert_eq!(catalog.status, "syncing");
}

#[tokio::test]
async fn auth_storage_pairing_device_and_session_roundtrip() {
    let pool = test_pool().await;
    let store_id = Uuid::from_u128(0xABC1);
    let now = Timestamp::now();
    let expires = now + apex_edge_clock::Duration::minutes(5);

    let pairing_id = create_device_pairing_code(&pool, store_id, "code-hash", "admin", expires, 3)
        .await
        .expect("create pairing code");
    let pairing = get_pairing_code_by_hash(&pool, "code-hash")
        .await
        .expect("fetch pairing")
        .expect("pairing exists");
    assert_eq!(pairing.id, pairing_id);
    assert_eq!(pairing.max_attempts, 3);

    increment_pairing_code_attempts(&pool, pairing_id)
        .await
        .expect("increment attempts");
    let pairing_after = get_pairing_code_by_hash(&pool, "code-hash")
        .await
        .expect("fetch pairing")
        .expect("pairing exists");
    assert_eq!(pairing_after.attempts, 1);

    let device_id = Uuid::new_v4();
    create_trusted_device(
        &pool,
        device_id,
        store_id,
        Uuid::nil(),
        "iPad-1",
        Some("ios"),
        "device-secret-hash",
    )
    .await
    .expect("create trusted device");
    let device = get_trusted_device(&pool, device_id)
        .await
        .expect("get device")
        .expect("device exists");
    assert_eq!(device.device_name, "iPad-1");
    assert_eq!(device.secret_hash, "device-secret-hash");
    assert!(device.revoked_at.is_none());

    consume_pairing_code(&pool, pairing_id, device_id)
        .await
        .expect("consume pairing");
    let pairing_consumed = get_pairing_code_by_hash(&pool, "code-hash")
        .await
        .expect("fetch pairing")
        .expect("pairing exists");
    assert!(pairing_consumed.consumed_at.is_some());

    upsert_associate_identity(
        &pool,
        "associate-1",
        store_id,
        Some("Associate One"),
        Some("a1@example.com"),
        r#"{"role":"cashier"}"#,
    )
    .await
    .expect("upsert associate identity");

    let session_id = Uuid::new_v4();
    create_auth_session(
        &pool,
        session_id,
        "associate-1",
        store_id,
        device_id,
        now + apex_edge_clock::Duration::minutes(5),
        now + apex_edge_clock::Duration::hours(8),
    )
    .await
    .expect("create session");
    let sess = get_auth_session(&pool, session_id)
        .await
        .expect("get session")
        .expect("session exists");
    assert_eq!(sess.associate_id, "associate-1");
    assert_eq!(sess.device_id, device_id);
    assert!(sess.revoked_at.is_none());

    revoke_auth_session(&pool, session_id)
        .await
        .expect("revoke session");
    let sess_after = get_auth_session(&pool, session_id)
        .await
        .expect("get session")
        .expect("session exists");
    assert!(sess_after.revoked_at.is_some());
}

#[tokio::test]
async fn coupon_definition_upsert_and_lookup_by_code() {
    let pool = test_pool().await;
    let store_id = Uuid::from_u128(0xCA01);
    let coupon = CouponDefinition {
        id: Uuid::new_v4(),
        code: "SAVE50".into(),
        promo_id: Uuid::new_v4(),
        max_redemptions_total: Some(100),
        max_redemptions_per_customer: Some(2),
        valid_from: Timestamp::now() - apex_edge_clock::Duration::minutes(5),
        valid_until: Some(Timestamp::now() + apex_edge_clock::Duration::minutes(5)),
        version: 1,
    };

    upsert_coupon_definition(&pool, store_id, &coupon)
        .await
        .expect("upsert coupon");
    let fetched = get_coupon_definition_by_code(&pool, store_id, "save50")
        .await
        .expect("get coupon")
        .expect("coupon exists");
    assert_eq!(fetched.id, coupon.id);
    assert_eq!(fetched.code, "SAVE50");
    assert_eq!(fetched.max_redemptions_total, Some(100));
    assert_eq!(fetched.max_redemptions_per_customer, Some(2));
}

fn minimal_ledger_entry(order_id: Uuid, submission_id: Uuid) -> NewOrderLedgerEntry {
    NewOrderLedgerEntry {
        order_id,
        cart_id: Uuid::new_v4(),
        store_id: Uuid::new_v4(),
        register_id: Uuid::new_v4(),
        shift_id: None,
        subtotal_cents: 500,
        discount_cents: 0,
        tax_cents: 0,
        total_cents: 500,
        submission_id: Some(submission_id),
        lines: vec![],
        payments: vec![],
        fiscal_provider: None,
        fiscal_id: None,
        fiscal_signature: None,
        fiscal_qr_payload: None,
        fiscal_signed_at: None,
        fiscal_pending: false,
    }
}

#[tokio::test]
async fn a_finalized_order_and_its_outbox_row_are_written_together() {
    let pool = test_pool().await;
    let order_id = Uuid::new_v4();
    let submission_id = Uuid::new_v4();

    insert_order_ledger_entry_with_outbox(
        &pool,
        &minimal_ledger_entry(order_id, submission_id),
        submission_id,
        r#"{"order":{}}"#,
    )
    .await
    .expect("insert order and outbox");

    assert!(fetch_order_ledger_entry(&pool, order_id)
        .await
        .expect("fetch order")
        .is_some());
    assert_eq!(
        outbox_row_status(&pool, submission_id)
            .await
            .expect("outbox status"),
        Some("pending".to_string())
    );
}

#[tokio::test]
async fn an_order_is_not_recorded_if_its_outbox_row_cannot_be() {
    // A sale that exists locally but was never queued for HQ is a sale HQ never hears
    // about, so the two writes must succeed or fail together.
    let pool = test_pool().await;
    let order_id = Uuid::new_v4();
    let submission_id = Uuid::new_v4();
    // Occupy the submission id so the outbox insert fails.
    insert_outbox(&pool, submission_id, r#"{"order":{}}"#)
        .await
        .expect("pre-existing outbox row");

    let result = insert_order_ledger_entry_with_outbox(
        &pool,
        &minimal_ledger_entry(order_id, submission_id),
        submission_id,
        r#"{"order":{}}"#,
    )
    .await;

    assert!(result.is_err(), "the outbox insert conflicts");
    assert!(
        fetch_order_ledger_entry(&pool, order_id)
            .await
            .expect("fetch order")
            .is_none(),
        "the ledger write was rolled back with it"
    );
}

async fn open_return(pool: &sqlx::SqlitePool) -> Uuid {
    let id = Uuid::new_v4();
    insert_return(
        pool,
        &NewReturn {
            id,
            store_id: Uuid::new_v4(),
            register_id: Uuid::new_v4(),
            shift_id: None,
            original_order_id: None,
            reason_code: None,
            approval_id: None,
        },
    )
    .await
    .expect("insert return");
    id
}

#[tokio::test]
async fn a_finalized_return_and_its_outbox_row_are_written_together() {
    let pool = test_pool().await;
    let return_id = open_return(&pool).await;
    let submission_id = Uuid::new_v4();

    finalize_return_row_with_outbox(&pool, return_id, submission_id, r#"{"ret":{}}"#)
        .await
        .expect("finalize return and queue it");

    let ret = fetch_return(&pool, return_id)
        .await
        .expect("fetch")
        .expect("row");
    assert_eq!(ret.state, "finalized");
    assert_eq!(
        outbox_row_status(&pool, submission_id)
            .await
            .expect("status"),
        Some("pending".to_string())
    );
}

#[tokio::test]
async fn a_return_is_not_finalized_if_its_outbox_row_cannot_be_written() {
    let pool = test_pool().await;
    let return_id = open_return(&pool).await;
    let submission_id = Uuid::new_v4();
    insert_outbox(&pool, submission_id, r#"{"ret":{}}"#)
        .await
        .expect("pre-existing outbox row");

    let result =
        finalize_return_row_with_outbox(&pool, return_id, submission_id, r#"{"ret":{}}"#).await;

    assert!(result.is_err(), "the outbox insert conflicts");
    let ret = fetch_return(&pool, return_id)
        .await
        .expect("fetch")
        .expect("row");
    assert_eq!(ret.state, "open", "the finalize was rolled back with it");
}

#[tokio::test]
async fn a_closed_shift_and_its_outbox_row_are_written_together() {
    let pool = test_pool().await;
    let shift_id = Uuid::new_v4();
    open_shift(
        &pool,
        shift_id,
        Uuid::new_v4(),
        Uuid::new_v4(),
        None,
        10_000,
    )
    .await
    .expect("open shift");
    let submission_id = Uuid::new_v4();

    close_shift_with_outbox(
        &pool,
        shift_id,
        10_000,
        10_000,
        0,
        submission_id,
        r#"{"shift":{}}"#,
    )
    .await
    .expect("close shift and queue it");

    let shift = fetch_shift(&pool, shift_id)
        .await
        .expect("fetch")
        .expect("row");
    assert_eq!(shift.state, "closed");
    assert_eq!(
        outbox_row_status(&pool, submission_id)
            .await
            .expect("status"),
        Some("pending".to_string())
    );
}

#[tokio::test]
async fn a_shift_stays_open_if_its_z_report_cannot_be_queued() {
    // A till that is closed locally but whose Z-report never reaches HQ leaves HQ's cash
    // reconciliation silently short a day.
    let pool = test_pool().await;
    let shift_id = Uuid::new_v4();
    open_shift(
        &pool,
        shift_id,
        Uuid::new_v4(),
        Uuid::new_v4(),
        None,
        10_000,
    )
    .await
    .expect("open shift");
    let submission_id = Uuid::new_v4();
    insert_outbox(&pool, submission_id, r#"{"shift":{}}"#)
        .await
        .expect("pre-existing outbox row");

    let result = close_shift_with_outbox(
        &pool,
        shift_id,
        10_000,
        10_000,
        0,
        submission_id,
        r#"{"shift":{}}"#,
    )
    .await;

    assert!(result.is_err(), "the outbox insert conflicts");
    let shift = fetch_shift(&pool, shift_id)
        .await
        .expect("fetch")
        .expect("row");
    assert_eq!(shift.state, "open", "the close was rolled back with it");
}
