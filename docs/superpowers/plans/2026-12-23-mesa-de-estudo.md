# Mesa de estudo: plano de implementação

> Execução: nativa, na sessão atual (superpowers:executing-plans).

**Objetivo:** implementar a direção B em todas as telas.

**Arquitetura:** tema e peças comuns em `engineroom-ui`; transições puras em
`features/`; efeitos em `*_actions.rs`; consulta de histórico em
application → sqlite → backend → bridge.

**Spec:** [2026-12-23-mesa-de-estudo-design.md](../specs/2026-12-23-mesa-de-estudo-design.md)

## Restrições globais

Barra 44; linha de lista 40; sessão 32; colunas 720/860; cantos 4/8/12; alvos ≥ 24;
`Page` e `ImportSource` gravados não mudam; rede só após confirmar; tempo por quadro
no máximo 10% pior; sem alterar o Rune; sem migração que quebre a versão anterior.

## Foco de revisão

1. Resultado de busca antigo que chega depois de outro texto: descartado.
2. Nome com acento, `%`, `_` ou aspas na busca: tratado como texto.
3. Lance solto ("e4") no campo: tratado como usuário, sem rede até confirmar.
4. Sessão muda de grupo durante o arraste: não perde a ordem gravada.
5. Ctrl K com diálogo aberto ou restauração em curso: não abre.

Cada item tem teste na tarefa dona do código (2, 2, 3, 1 e 4).

## Tarefas

- [ ] **1. Base e lateral.** `theme.rs` (cores), `primitives.rs` (`bar`, `rows`,
  `screen`), `shell.rs`, `session_style.rs`. Produz `SessionState {YourTurn,
  Running, Ready}` e `State::session_state(key)`, `State::session_label(key)`.
  Testes: contraste; grupos na ordem e vazios ausentes; ordem global preservada;
  arraste entre grupos recusado; nomes repetidos numerados.
- [ ] **2. Busca e Histórico.** `GameFilter { text, result, since }` em
  application; `list_games(limit, cursor, filter)`; `Query::ListGames { cursor,
  filter, request_id }`; `history.rs` nas duas camadas. Testes: acento, `%`/`_`,
  resultado, período, paginação com filtro, resposta atrasada.
- [ ] **3. Campo, Início e Revisar.** `features/study.rs` com `StudyInput {Empty,
  Game, Username, Invalid}` e `classify(&str)`; `components/study.rs`; `start.rs`;
  `home.rs`. Testes: classificação; Enter não busca enquanto digita; arquivo solto
  nas duas telas; rascunho antigo abre.
- [ ] **4. Ctrl K.** `features/palette.rs`, `palette_actions.rs`,
  `components/palette.rs`. Testes: ordem dos grupos; ações disponíveis; setas,
  Enter, Esc; bloqueio sobre diálogos; foco devolvido.
- [ ] **5. Revisão e Jogar.** `review.rs`, `play.rs`, `layout.rs`,
  `position_preview.rs`. Testes: tabuleiro ≥ 720 em 1440×900; navegação presente com
  painel aberto, fechado e empilhado.
- [ ] **6. Puzzles e Configurações.** `puzzles.rs`, `settings.rs`; depois a
  sequência completa de verificação e as capturas nos dois temas.

Ao fim de cada tarefa: `cargo fmt`, clippy com `-D warnings`, `cargo test
--workspace` e capturas das cenas afetadas.
