use fjall::{KeyspaceCreateOptions, OptimisticTxDatabase, Readable};
use std::ops::Bound;

/// Regression repro: WriteTransaction::range records arbitrary caller RangeBounds
/// in ConflictManager without filtering empty/inverted bounds. On commit(),
/// ConflictManager::has_conflict passes those raw bounds to BTreeSet::range while
/// holding Oracle::write_serialize_lock, panicking in both debug and release builds
/// and permanently poisoning the database's commit mutex.
#[test]
fn repro_optimistic_tx_inverted_range_panics_and_poisons_db() -> fjall::Result<()> {
    let dir = tempfile::tempdir()?;
    let db = OptimisticTxDatabase::builder(&dir).open()?;
    let ks = db.keyspace("ks", KeyspaceCreateOptions::default)?;

    let mut tx1 = db.write_tx()?;
    let mut tx2 = db.write_tx()?;

    // Inverted range ("z".."a") is accepted cleanly by tx2.range() (returns empty iter).
    let items: Vec<_> = tx2.range(&ks, "z".."a").collect();
    assert!(items.is_empty());

    // tx1 commits a write to the same keyspace.
    tx1.insert(&ks, "m", "1");
    tx1.commit()?.expect("tx1 should commit");

    // tx2 writes an unrelated key and commits.
    // On unmodified upstream, this panics in BTreeSet::range while holding
    // Oracle::write_serialize_lock, permanently poisoning every future commit!
    tx2.insert(&ks, "x", "2");
    let outcome = tx2.commit()?;
    assert!(
        outcome.is_ok(),
        "empty inverted range read must not conflict or panic on commit"
    );

    // Verify subsequent transactions still work cleanly (mutex not poisoned).
    let mut tx3 = db.write_tx()?;
    tx3.insert(&ks, "y", "3");
    tx3.commit()?.expect("tx3 should commit");
    assert_eq!(Some(b"3".as_slice()), ks.get("y")?.as_deref());

    Ok(())
}

#[test]
fn repro_optimistic_tx_excluded_equal_range_panics_and_poisons_db() -> fjall::Result<()> {
    let dir = tempfile::tempdir()?;
    let db = OptimisticTxDatabase::builder(&dir).open()?;
    let ks = db.keyspace("ks", KeyspaceCreateOptions::default)?;

    let mut tx1 = db.write_tx()?;
    let mut tx2 = db.write_tx()?;

    let items: Vec<_> = tx2
        .range::<Vec<u8>, _>(&ks, (Bound::Excluded(b"a".to_vec()), Bound::Excluded(b"a".to_vec())))
        .collect();
    assert!(items.is_empty());

    tx1.insert(&ks, "m", "1");
    tx1.commit()?.expect("tx1 should commit");

    tx2.insert(&ks, "x", "2");
    let outcome = tx2.commit()?;
    assert!(
        outcome.is_ok(),
        "empty (Excluded(a), Excluded(a)) range read must not conflict or panic on commit"
    );

    Ok(())
}

