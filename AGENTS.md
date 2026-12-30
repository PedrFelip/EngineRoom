# AGENTS.md

EngineRoom é um aplicativo desktop Rust/Rune para jogar contra o Stockfish 19 e revisar
partidas de xadrez localmente. O README raiz descreve o produto e os comandos.

## Desenvolvimento e verificação

Execute os comandos na raiz. Para iniciar o aplicativo, use
`node scripts/fetch-stockfish.mjs` e depois `cargo run --locked`.

Para desenvolvimento iterativo, instale o Rune CLI na revisão do manifesto
conforme o README e use `rune dev`. Com Rust nightly e `dx` 0.7.10 no Linux
ou macOS, o modo automático aplica edições compatíveis em corpos de funções
de `crates/engineroom-rune/src/components/` sem reiniciar. Mudanças estruturais
ou fora dessa pasta reiniciam o app. Use `rune dev --mode restart` para
dispensar o hot reload e `rune doctor` para diagnóstico.
O teste `rune_pin_and_patches_stay_consistent_and_used` valida
os pins do projeto, pois `rune check` também exige o patch não usado de
`sctk-adwaita`.

Antes de concluir alterações, rode a sequência abaixo. A variável aponta
para o motor baixado no passo anterior.

```sh
node --test scripts/fetch-stockfish.test.mjs
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo test --workspace --locked
ENGINE_ROOM_STOCKFISH="$PWD/binaries/stockfish-$(rustc -vV | sed -n 's/^host: //p')" \
  cargo test --locked -p engineroom-rune real_stockfish -- --ignored --test-threads=1
./scripts/check-headless.sh
./scripts/check-responsive.sh
```

Para alterações na automação de release, execute também os testes e a validação de versão.

```sh
python -m unittest discover -s .github/scripts -p 'test_*.py'
python .github/scripts/release_version.py --product rune
(cd .github/scripts && bun install --frozen-lockfile && bun run test)
```

## Arquitetura

- O domínio, os perfis, a pontuação, o pipeline, as portas, as sessões e o
  controle de recursos ficam em `crates/engineroom-application`. Use engines
  falsas nos testes.
- `crates/engineroom-uci` gerencia Stockfish e seu ciclo de vida.
  O lease é exclusivo e só é liberado após encerrar e aguardar os processos.
  A navegação mais recente invalida buscas ao vivo anteriores.
- `crates/engineroom-backend` expõe o runtime por `BackendHandle`
  (`Command`, `Query`, um único `drain` de `BackendEvent` e `BackendError`
  estruturado). Cada ator tem fila própria e limitada (`runtime/queue.rs`).
  Filas cheias rejeitam com `Busy` sem bloquear, cancelamentos e fechamentos
  sempre entram, e fechar uma sessão não bloqueia as outras.
  Cada ator fica em `runtime/actors/`. Adaptadores concretos (SQLite,
  Stockfish, HTTP) só são expostos por `host::adapters`.
  `crates/engineroom-backend/tests/architecture.rs` verifica a direção das
  dependências.
- `crates/engineroom-sqlite` mantém cache, histórico e migrações idempotentes.
  Preserve consultas de cobertura, tratamento de corrupção e erros de I/O.

## Interface e sessões

O pacote `engineroom-rune` usa o manifesto da raiz e o código em
`crates/engineroom-rune/src`. O tema, os ícones e os componentes reutilizáveis
ficam em `crates/engineroom-ui`.

- Mantenha as transições puras em `features/` e os efeitos nos módulos de
  `State`, como `*_actions.rs`. Componentes visuais delegam I/O e tarefas
  às portas e à bridge. Chess.com usa HTTP nativo com limites e cancelamento
  no backend.
- Em `session_transitions.rs`, use `begin_transition` antes de mudar a seleção
  e `finish_transition` para exibir a página. Cada revisão (`Workspace`) ou
  partida (`Play`) mantém seus próprios dados. Selecione por chave, sem copiar
  dados para uma sessão ativa.
- Preserve a ordem de entrega de `event_routing.rs`. Encaminhe respostas à
  sessão de origem mesmo após trocar de tela. O turno do adversário continua
  em segundo plano, mas as ajudas só analisam a partida visível.
- Na persistência, marque as sessões alteradas e registre as exclusões.
  Evite percorrer todas as sessões a cada poll. O worker grava as alterações
  e os metadados na mesma transação em `workspace.sqlite3`. Preserve o
  `workspace.json` legado na migração. Consulte `docs/persistencia-workspace.md`.

## Desempenho

Para medir renderização e runtime, use `./scripts/perf-metrics.sh head.jsonl 3`.
O script acrescenta amostras ao arquivo. Use arquivos separados para a base
e a alteração e compare com
`python3 .github/scripts/perf_compare.py --base base.jsonl --head head.jsonl`.
Mantenha `engineroom-metrics` como dependência de desenvolvimento.

## Dependências e empacotamento

- Rune, rune-kit e rune-theme-opencode usam o mesmo `rev` do `dev` em todos os
  manifestos, mais o bloco `[patch.crates-io]` do manifesto raiz com o mesmo `rev`.
  Ao atualizar o pin, confira a lista atual de patches no `Cargo.toml` do upstream
  e inclua só os que entram no grafo. `sctk-adwaita` fica de fora enquanto a
  feature `wayland-csd-frame` do Rune estiver desligada (o `Cargo.lock` não deve
  ter `[[patch.unused]]`).
- O sidecar baixado fica em `binaries/stockfish-<triple>`. Os pacotes o
  colocam ao lado do executável. Não inclua binários baixados no Git.
- O pacote Nix fica em `flake.nix` e `nix/`. A versão e as dependências vêm de
  `Cargo.toml` e `Cargo.lock`. Ao trocar o Stockfish em
  `scripts/fetch-stockfish.mjs`, atualize também `nix/stockfish.nix`.
- Preserve `LICENSE`, `RUNE-LICENSE.txt` e avisos de terceiros nos pacotes.

## Releases

Use PRs Conventional Commit para `develop` e squash merge. Promova `develop`
para `main` com merge commit. O Release Please cria um draft e a publicação
exige checks e instaladores AppImage e NSIS verificados no commit da tag.
Mantenha o gate terminal `CI passed`. A retomada manual usa uma tag existente.
Detalhes em `docs/releases.md`.
