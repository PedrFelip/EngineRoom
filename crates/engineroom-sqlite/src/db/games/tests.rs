use super::*;
use crate::db::open_memory;

fn partida_exemplo() -> NewGame {
    NewGame {
        pgn: "1. e4 e5".to_string(),
        white: "Brancas".to_string(),
        black: "Pretas".to_string(),
        result: "1-0".to_string(),
        plies: 2,
        engine_tier: "balanced".to_string(),
        mode: Mode::Depth,
        analysis_kind: "manual".to_string(),
        depth: 20,
        multipv: 1,
        accuracy_white: 98.5,
        accuracy_black: 91.0,
        review_json: r#"{"positions":[],"moves":[]}"#.to_string(),
    }
}

#[test]
fn partida_salva_em_modo_time_preserva_mode_e_movetime() {
    let conn = open_memory().unwrap();
    let mut game = partida_exemplo();
    game.engine_tier = "time".to_string();
    game.mode = Mode::Time;
    game.depth = 5000; // movetimeMs
    game.multipv = 3;
    let id = Store::new(&conn).save(&game).unwrap();

    let recovered = Store::new(&conn).get(id).unwrap().unwrap();

    assert_eq!(recovered.summary.mode, Mode::Time);
    assert_eq!(recovered.summary.depth, 5000);
    assert_eq!(recovered.summary.multipv, 3);
}

#[test]
fn partida_em_modo_time_coexiste_com_depth_na_mesma_pgn() {
    let conn = open_memory().unwrap();
    let store = Store::new(&conn);
    let mut depth_game = partida_exemplo();
    depth_game.pgn = "1. d4 d5".to_string();
    store.save(&depth_game).unwrap();

    let mut time_game = partida_exemplo();
    time_game.pgn = "1. d4 d5".to_string();
    time_game.mode = Mode::Time;
    time_game.depth = 3000;
    store.save(&time_game).unwrap();

    let lista = store
        .list_page(50, None, &Default::default())
        .unwrap()
        .games;
    assert_eq!(lista.len(), 2, "mesma PGN, modos diferentes = 2 entradas");
}

#[test]
fn perfil_automatico_coexiste_com_tempo_manual_na_mesma_pgn() {
    let conn = open_memory().unwrap();
    let store = Store::new(&conn);
    let mut manual = partida_exemplo();
    manual.mode = Mode::Time;
    manual.depth = 1500;
    store.save(&manual).unwrap();

    let mut automatico = partida_exemplo();
    automatico.mode = Mode::Time;
    automatico.analysis_kind = "auto-fast".to_string();
    automatico.depth = 1500;
    store.save(&automatico).unwrap();

    let lista = store
        .list_page(50, None, &Default::default())
        .unwrap()
        .games;
    assert_eq!(lista.len(), 2);
    assert!(lista.iter().any(|game| game.analysis_kind == "auto-fast"));
    assert!(lista.iter().any(|game| game.analysis_kind == "manual"));
}

#[test]
fn partida_salva_e_recuperada_com_pgn_e_revisao_intactos() {
    let conn = open_memory().unwrap();
    let store = Store::new(&conn);
    let id = store.save(&partida_exemplo()).unwrap();

    let game = store.get(id).unwrap().unwrap();

    assert_eq!(game.summary.white, "Brancas");
    assert_eq!(game.summary.black, "Pretas");
    assert_eq!(game.summary.result, "1-0");
    assert_eq!(game.summary.plies, 2);
    assert_eq!(game.summary.engine_tier, "balanced");
    assert_eq!(game.summary.accuracy_white, 98.5);
    assert_eq!(game.pgn, "1. e4 e5");
    assert_eq!(game.review_json, r#"{"positions":[],"moves":[]}"#);
}

#[test]
fn lista_devolve_mais_recentes_primeiro() {
    let conn = open_memory().unwrap();
    let store = Store::new(&conn);
    let mut antiga = partida_exemplo();
    antiga.white = "Antiga".to_string();
    store.save(&antiga).unwrap();
    let mut recente = partida_exemplo();
    recente.pgn = "1. d4 d5".to_string();
    recente.white = "Recente".to_string();
    store.save(&recente).unwrap();

    let lista = store
        .list_page(50, None, &Default::default())
        .unwrap()
        .games;

    assert_eq!(lista.len(), 2);
    assert_eq!(lista[0].white, "Recente");
    assert_eq!(lista[1].white, "Antiga");
}

#[test]
fn lista_pagina_por_cursor_sem_repetir_partidas() -> Result<(), Box<dyn std::error::Error>> {
    let conn = open_memory()?;
    let store = Store::new(&conn);
    for white in ["Primeira", "Segunda", "Terceira"] {
        let mut game = partida_exemplo();
        game.pgn = format!("1. {white}");
        game.white = white.to_string();
        store.save(&game)?;
    }

    let first = store.list_page(2, None, &Default::default())?;
    let cursor = first
        .next_cursor
        .as_ref()
        .ok_or("deve haver próxima página")?;
    let second = store.list_page(2, Some(cursor), &Default::default())?;

    assert_eq!(first.total, 3);
    assert_eq!(first.games.len(), 2);
    assert_eq!(second.games.len(), 1);
    assert!(second.next_cursor.is_none());
    assert!(
        first
            .games
            .iter()
            .all(|game| second.games.iter().all(|next| next.id != game.id))
    );
    Ok(())
}

#[test]
fn reanalise_com_mesma_chave_substitui_entrada() {
    let conn = open_memory().unwrap();
    let store = Store::new(&conn);
    store.save(&partida_exemplo()).unwrap();
    let mut nova = partida_exemplo();
    nova.accuracy_white = 100.0;
    nova.review_json = r#"{"nova":true}"#.to_string();

    let id = store.save(&nova).unwrap();

    let lista = store
        .list_page(50, None, &Default::default())
        .unwrap()
        .games;
    assert_eq!(lista.len(), 1);
    assert_eq!(lista[0].accuracy_white, 100.0);
    let game = store.get(id).unwrap().unwrap();
    assert_eq!(game.review_json, r#"{"nova":true}"#);
}

#[test]
fn delete_remove_partida_do_store() {
    let conn = open_memory().unwrap();
    let store = Store::new(&conn);
    let id = store.save(&partida_exemplo()).unwrap();

    store.remove(id).unwrap();

    assert_eq!(store.get(id).unwrap(), None);
    assert!(
        store
            .list_page(50, None, &Default::default())
            .unwrap()
            .games
            .is_empty()
    );
}

#[test]
fn clear_games_esvazia_store_de_partidas() {
    let conn = open_memory().unwrap();
    let store = Store::new(&conn);
    store.save(&partida_exemplo()).unwrap();
    let mut outra = partida_exemplo();
    outra.pgn = "1. d4 d5".to_string();
    store.save(&outra).unwrap();
    assert_eq!(
        store
            .list_page(50, None, &Default::default())
            .unwrap()
            .games
            .len(),
        2,
        "pré-condição"
    );

    store.clear().unwrap();

    assert!(
        store
            .list_page(50, None, &Default::default())
            .unwrap()
            .games
            .is_empty()
    );
}

fn salva(store: &Store, white: &str, black: &str, result: &str, created_at: &str) -> i64 {
    let mut game = partida_exemplo();
    game.pgn = format!("{white} {black} {created_at}");
    (game.white, game.black, game.result) = (white.into(), black.into(), result.into());
    let id = store.save(&game).unwrap();
    store
        .conn
        .execute(
            "UPDATE games SET created_at = ?1 WHERE id = ?2",
            (created_at, id),
        )
        .unwrap();
    id
}

fn busca(text: &str) -> GameFilter {
    GameFilter {
        text: text.into(),
        ..GameFilter::default()
    }
}

#[test]
fn a_busca_ignora_acentos_e_trata_curingas_como_texto() {
    let conn = open_memory().unwrap();
    let store = Store::new(&conn);
    let jose = salva(&store, "José Silva", "Ana", "1-0", "2026-12-01 10:00:00");
    let percent = salva(&store, "100%_x", "d'Ávila", "0-1", "2026-12-02 10:00:00");
    salva(&store, "Marina", "Bruno", "1-0", "2026-12-03 10:00:00");
    let ids = |text: &str| -> Vec<i64> {
        let page = store.list_page(50, None, &busca(text)).unwrap();
        assert_eq!(page.total, page.games.len() as i64);
        page.games.iter().map(|game| game.id).collect()
    };
    assert_eq!(ids("JOSE"), [jose]);
    assert_eq!(ids("ana silva"), [jose]);
    assert_eq!(ids("%"), [percent]);
    assert_eq!(ids("_"), [percent]);
    assert_eq!(ids("d'avila"), [percent]);
    assert_eq!(ids("' OR 1=1 --"), [] as [i64; 0]);
    assert_eq!(ids("  ").len(), 3);
}

#[test]
fn resultado_e_periodo_filtram_com_e_sem_texto() {
    let conn = open_memory().unwrap();
    let store = Store::new(&conn);
    salva(&store, "Ana", "Bo", "1-0", "2026-11-01 10:00:00");
    let recent = salva(&store, "Ana", "Bo", "1-0", "2026-12-01 10:00:00");
    let lost = salva(&store, "Ana", "Bo", "0-1", "2026-12-02 10:00:00");
    for text in ["", "ana"] {
        let mut filter = busca(text);
        filter.since = Some("2026-12-01 10:00:00".into());
        let ids = |filter: &GameFilter| -> (i64, Vec<i64>) {
            let page = store.list_page(50, None, filter).unwrap();
            (page.total, page.games.iter().map(|game| game.id).collect())
        };
        assert_eq!(ids(&filter), (2, vec![lost, recent]));
        filter.result = Some("1-0".into());
        assert_eq!(ids(&filter), (1, vec![recent]));
        filter.since = None;
        assert_eq!(ids(&filter).0, 2);
    }
}

#[test]
fn a_busca_pagina_sem_repetir_nem_pular_partidas() {
    let conn = open_memory().unwrap();
    let store = Store::new(&conn);
    for i in 0..7 {
        // Games saved in the same second are ordered by id.
        let second = i / 3;
        let created_at = format!("2026-12-01 10:00:0{second}");
        salva(&store, "Ana", &format!("Rival {i}"), "1-0", &created_at);
        salva(&store, "Zé", &format!("Outro {i}"), "1-0", &created_at);
    }
    let mut seen = Vec::new();
    let mut cursor = None;
    loop {
        let page = store.list_page(3, cursor.as_ref(), &busca("ana")).unwrap();
        assert_eq!(page.total, 7);
        seen.extend(page.games.iter().map(|game| game.black.clone()));
        cursor = page.next_cursor;
        if cursor.is_none() {
            break;
        }
    }
    let expected: Vec<_> = (0..7).rev().map(|i| format!("Rival {i}")).collect();
    assert_eq!(seen, expected);
}
