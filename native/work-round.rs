// Opt-in integration test, included from the service tests by native/test.py.
// The actual PWP service runs against its own tables on this disposable chain.
#[psibase::test_case(packages("Chat"))]
fn work_native_matches_pwp_after_late_open(chain: psibase::Chain) -> Outcome {
    let pwp = account!("pwp");
    chain.deploy_service(pwp, include_bytes!("pwp.wasm"))?;
    let [alice, bob, _, _] = people(&chain)?;
    pass(&chain, 1_700_000_000);
    create(&chain, alice, "talk")?;
    join(&chain, bob, "talk")?;
    Wrapper::push_from(&chain, alice)
        .setWork("talk".into(), 1)
        .get()?;
    let read = |win: u32| {
        let query = format!(
            r#"{{ roomWork(name:"talk",revision:0,account:"bob",window:{win}) {{
            now window difficulty seed program native
        }} }}"#
        );
        answer(&chain, Some(alice), &query)["roomWork"].clone()
    };
    let initial = read(0);
    assert_eq!(initial["native"], false);
    let send = |sender: AccountNumber, method: MethodNumber, raw: Vec<u8>| {
        let mut trx = Transaction {
            tapos: Default::default(),
            actions: vec![Action {
                sender,
                service: pwp,
                method,
                rawData: raw.into(),
            }],
            claims: vec![],
        };
        chain.fill_tapos(&mut trx, 2);
        let trace = chain.push(&SignedTransaction {
            transaction: psio::pssz::Nested::new(&trx).unwrap(),
            proofs: Default::default(),
            subjectiveData: None,
        });
        assert_eq!(trace.error_text(), None);
        let ret = &trace.action_traces.last().unwrap().raw_retval;
        if ret.is_empty() {
            vec![]
        } else {
            psio::from_pssz::<Vec<Vec<u8>>>(&ret)
                .unwrap()
                .into_iter()
                .next()
                .unwrap_or_default()
        }
    };
    send(pwp, method!("start"), psio::to_pssz(&(1u32, 0u64, 14u8)));
    let window = psio::from_pssz::<u32>(&send(bob, method!("open"), psio::to_pssz(&()))).unwrap();
    chain.start_block();
    let result = read(window);
    assert_eq!(result["native"], true);
    let (w, seed, difficulty, program, _) =
        psio::from_pssz::<Option<(u32, [u8; 32], u8, [u8; 32], u32)>>(&send(
            alice,
            method!("workRound"),
            psio::to_pssz(&()),
        ))
        .unwrap()
        .unwrap();
    assert_eq!(window, w);
    assert_eq!(result["window"], w);
    assert_eq!(result["difficulty"], difficulty);
    assert_eq!(result["seed"], serde_json::json!(seed));
    assert_eq!(result["program"], serde_json::json!(program));
    assert_eq!(read(window | (1 << 31))["seed"], initial["seed"]);
    // New reservations use a native window only while 600 seconds remain.
    let at_age = |age| {
        let at = window * 420 + age;
        pass(&chain, i64::from(at - now(&chain)));
        let quote = read(0);
        assert_eq!(quote["now"], at);
        quote
    };
    assert_eq!(at_age(240)["native"], true);
    assert_eq!(at_age(241)["native"], false);
    assert_eq!(read(window)["native"], true);
    // A previous window still accepts work. After two windows PWP stops
    // authenticating this seed, so it must not be returned as native.
    pass(&chain, 420);
    assert_eq!(read(window)["program"], result["program"]);
    pass(&chain, 420);
    assert_eq!(read(window)["native"], false);
    Ok(())
}
