# Changelog

## [3.5.0](https://github.com/PedrFelip/EngineRoom/compare/v3.4.1...v3.5.0) (2026-12-29)


### Funcionalidades

* adiciona puzzles offline e aprimora o treino e a revisão de partidas ([a8fad62](https://github.com/PedrFelip/EngineRoom/commit/a8fad623d4e07fa8aa7b4bb48b5d6e7b2056aca4))
* **puzzles:** treino offline com puzzles do Lichess, puzzle diário e metas ([#154](https://github.com/PedrFelip/EngineRoom/issues/154)) ([b3f1f4b](https://github.com/PedrFelip/EngineRoom/commit/b3f1f4b6fbf62087120f9cd628701ce7c1674fce))
* **rune:** treino do melhor lance e personalização de anotações PGN ([5a9c57e](https://github.com/PedrFelip/EngineRoom/commit/5a9c57ec47eb9cf9862f1e6e964f1f0754323c73))


### Correções

* **backend:** preserva tags e resultado no PGN e rejeita listas Luau esparsas ([fed163c](https://github.com/PedrFelip/EngineRoom/commit/fed163c3546bf5afd5b75fc75d0ed9bc7793db5e))
* **rune:** evita duplicar a exportação de PGN com o resumo visível ([09fdaaf](https://github.com/PedrFelip/EngineRoom/commit/09fdaafe4ef8bf4dfe54c0a1a53e00ef0d367ae3))
* **rune:** isola erros de tentativas e valida buscas antes de configurar o motor ([1b80bb4](https://github.com/PedrFelip/EngineRoom/commit/1b80bb49d23ce9db2f123b7b8cf209c7fa6b7aad))
* **rune:** mantém feedback e ações visíveis no modo compacto e corrige nomes acessíveis ([4a88d5c](https://github.com/PedrFelip/EngineRoom/commit/4a88d5cad6a2e989f54b2e87d907712556653b40))

## [3.4.1](https://github.com/PedrFelip/EngineRoom/compare/v3.4.0...v3.4.1) (2026-12-15)


### Desempenho

* **play:** oponente responde 270 ms mais rápido e ajudas de treino 2× mais rápidas ([#147](https://github.com/PedrFelip/EngineRoom/issues/147)) ([a56c72f](https://github.com/PedrFelip/EngineRoom/commit/a56c72fc30d48ca3fbd6957b66ad359fe0112371))
* **sqlite:** consultas ao cache até 7× mais rápidas reaproveitando conexões ([#145](https://github.com/PedrFelip/EngineRoom/issues/145)) ([f01ed56](https://github.com/PedrFelip/EngineRoom/commit/f01ed5693cf81283be75733456447165caf73c48))
* **sqlite:** gravações no cache 100× mais rápidas em disco com WAL ([#146](https://github.com/PedrFelip/EngineRoom/issues/146)) ([a1e547c](https://github.com/PedrFelip/EngineRoom/commit/a1e547c9a4068463ab591a2b11649449e462552e))

## [3.4.0](https://github.com/PedrFelip/EngineRoom/compare/v3.3.0...v3.4.0) (2026-12-15)


### Funcionalidades

* **backend:** exportação de PGN rastreada e encerramento com prazo ([f6fc57a](https://github.com/PedrFelip/EngineRoom/commit/f6fc57a0cc08895699d6f5143bfd2f89db78f388))
* **dev:** habilita hot reload dos componentes com Rune e Dioxus CLI ([627ea37](https://github.com/PedrFelip/EngineRoom/commit/627ea37fd7e4897571a9e88f71c3859cfebc86da))
* exportação de PGN em segundo plano e revisão mais fluida ([f5f35f0](https://github.com/PedrFelip/EngineRoom/commit/f5f35f0e3a959c4a5837f74c6a7753754bcdeacd))
* **rune:** diálogo nativo de salvar e estado de export por request id ([b5883b6](https://github.com/PedrFelip/EngineRoom/commit/b5883b64e0c4c9948a4cf67b3a80b98ab143e7fc))


### Correções

* corrige objeções da revisão do ciclo de vida de tarefas ([6cab3ac](https://github.com/PedrFelip/EngineRoom/commit/6cab3acf66f24d37c0e911894e0caf7ad5cc8188))
* corrige objeções da rodada 1 do Council ([7753c11](https://github.com/PedrFelip/EngineRoom/commit/7753c1164fab42a49df49c9f6921efa4cf161430))
* fecha objeções restantes da rodada 1 do Council ([9fc73a9](https://github.com/PedrFelip/EngineRoom/commit/9fc73a9d82348ad727a2451e3c5907a65e327b69))
* **perf:** aplica a revisão do Council ao harness, à CI e à UI virtualizada ([dc9aeaf](https://github.com/PedrFelip/EngineRoom/commit/dc9aeaff0188d6da0569327f467c8aec04522e85))
* **perf:** fecha os achados da segunda rodada do Council ([3f5fb3b](https://github.com/PedrFelip/EngineRoom/commit/3f5fb3b47cd4a8e278c161550c97f1ddcd7cee4a))
* **rune:** preserva play-page sob page-body e checa identidade no responsivo ([2798a79](https://github.com/PedrFelip/EngineRoom/commit/2798a798f42fa50310cad73d51e0e0a1c40f36c7))
* **state:** aplica as objeções da segunda rodada do Council ([199d1d2](https://github.com/PedrFelip/EngineRoom/commit/199d1d29da7c9ce7fbd3c18cef373ce7ea8d3a23))
* **state:** evita capturas de campos não salvos em busca ao vivo e Play ([c811f46](https://github.com/PedrFelip/EngineRoom/commit/c811f46ce90faeecf639866521518605fc373a3d))
* **uci:** encerramento do motor com kill síncrono e prazo no wait ([fa48c35](https://github.com/PedrFelip/EngineRoom/commit/fa48c3511f15cc87eb9643ef05f2755fbc8d1cf9))
* **workspace:** protege restauração e seleção no checkpoint ([c4773a0](https://github.com/PedrFelip/EngineRoom/commit/c4773a009fd0392de0f79238584400c63d37e8a0))


### Desempenho

* **rune:** serviço de áudio persistente e keys estáveis nas páginas ([#133](https://github.com/PedrFelip/EngineRoom/issues/133)) ([79511b6](https://github.com/PedrFelip/EngineRoom/commit/79511b6e1f7f742f8623675551cc4f49910e3d56))
* **rune:** virtualiza histórico e lances e mede frames, filas e latência ([8e8d2de](https://github.com/PedrFelip/EngineRoom/commit/8e8d2de3623eb472d4d538e6fc9ce1f2ba459c35))
* **rune:** virtualiza histórico e lances e mede frames, filas e latência ([e2d2e32](https://github.com/PedrFelip/EngineRoom/commit/e2d2e32017626a8c8217dbfdd372a8ffbc4a4239))
* **workspace:** persiste sessões incrementalmente ([e110a16](https://github.com/PedrFelip/EngineRoom/commit/e110a169a6bce74616e27ab90c162e58d57746fa))
* **workspace:** persiste sessões incrementalmente ([d783ed1](https://github.com/PedrFelip/EngineRoom/commit/d783ed1cd21d01bb111ccb9d05caf11d6023c42f))

## [3.3.0](https://github.com/PedrFelip/EngineRoom/compare/v3.2.3...v3.3.0) (2026-12-14)


### Funcionalidades

* **backend:** fechar uma revisão não trava mais as outras e filas cheias não congelam o app ([cbe051e](https://github.com/PedrFelip/EngineRoom/commit/cbe051ef06708c483760b8cecf3297023983bd93))


### Correções

* **application:** libera o ID da sessão antes de concluir o fechamento ([d8a6ed6](https://github.com/PedrFelip/EngineRoom/commit/d8a6ed6c1e3b147708608189525d4159fe4e8a9f))
* **backend:** descarta análise pendente coberta por cancelamento mais novo ([e6147ac](https://github.com/PedrFelip/EngineRoom/commit/e6147ac9de8f062fd00b98b1097ce7250d264472))
* **backend:** limita intents adiados e garante confirmação de aberturas ([d23ffda](https://github.com/PedrFelip/EngineRoom/commit/d23ffdab596ae9b59599967e21511abb8b266644))
* preserva a análise ao vivo e permite reabrir sessões imediatamente ([169e20e](https://github.com/PedrFelip/EngineRoom/commit/169e20ec8ac5e84129dbdbeaef5bb47bb82f021f))
* **rune:** mantém análise ao vivo quando a fila de sessões está ocupada ([23b58a6](https://github.com/PedrFelip/EngineRoom/commit/23b58a694c339029bfc8ba28481a858971afcb9f))

## [3.2.3](https://github.com/PedrFelip/EngineRoom/compare/v3.2.2...v3.2.3) (2026-12-13)


### Correções

* **import:** informa partidas ignoradas sem interromper a paginação ([495acad](https://github.com/PedrFelip/EngineRoom/commit/495acad36df315b9cb78e556db28be501d9798b0))
* **import:** pagina o histórico do Chess.com sem alertas de limite ([7e50e7d](https://github.com/PedrFelip/EngineRoom/commit/7e50e7d0b91e2e8689bc26c99bc5cbac83de8f65))
* **import:** pagina o histórico do Chess.com sem alertas de limite ([a512db5](https://github.com/PedrFelip/EngineRoom/commit/a512db5f4d5078c1f37d47de11b4e7cd0aeda129))


### Desempenho

* otimiza a troca de sessões e isola o runtime de análise no backend ([66b78df](https://github.com/PedrFelip/EngineRoom/commit/66b78df389430fce8e7d4ea803584ed97941244a))
* promove a troca de sessões e a importação do Chess.com para main ([9c25115](https://github.com/PedrFelip/EngineRoom/commit/9c2511577179297bac9c881e48c60aac7c1d23d8))

## [3.2.2](https://github.com/PedrFelip/EngineRoom/compare/v3.2.1...v3.2.2) (2026-12-13)


### Desempenho

* promove otimizações de revisão e renderização para main ([f5b3987](https://github.com/PedrFelip/EngineRoom/commit/f5b3987ce55df1439498462b686665349eb68b61))
* **review:** reduz alocações da montagem da revisão ao mover lotes e reutilizar rankings ([893c1a8](https://github.com/PedrFelip/EngineRoom/commit/893c1a81d6c7bf3580fd696e93e735d375e38175))
* **rune:** reduz a resolução de análise por quadro e os clones na troca de sessão ([17e8c2f](https://github.com/PedrFelip/EngineRoom/commit/17e8c2f9d1ee649861e67cacd7861a9ee1aa5cd9))

## [3.2.1](https://github.com/PedrFelip/EngineRoom/compare/v3.2.0...v3.2.1) (2026-12-13)


### Desempenho

* promove otimizações da revisão para main ([526f39a](https://github.com/PedrFelip/EngineRoom/commit/526f39a5589d754fa89f3a7e4dbc9407e352e151))
* **review:** compartilha variações e compacta lances e avaliações ([#114](https://github.com/PedrFelip/EngineRoom/issues/114)) ([3aac35e](https://github.com/PedrFelip/EngineRoom/commit/3aac35e6fc6235533d71fe44a5cada0b8ee9a244))

## [3.2.0](https://github.com/PedrFelip/EngineRoom/compare/v3.1.1...v3.2.0) (2026-12-09)


### Funcionalidades

* promote EngineRoom 3.2 changes to main ([492c204](https://github.com/PedrFelip/EngineRoom/commit/492c204ef7c21abcf388a33bafbcdf5acb710539))
* **ui:** make every screen speak the same Rune language ([#111](https://github.com/PedrFelip/EngineRoom/issues/111)) ([9a97eb8](https://github.com/PedrFelip/EngineRoom/commit/9a97eb837c6fd9e8cc5cf9e719b66741f1c3dbc4))

## [3.1.1](https://github.com/PedrFelip/EngineRoom/compare/v3.1.0...v3.1.1) (2026-12-04)


### Desempenho

* **Inicialização mais rápida.** A janela principal aparece mais cedo ao abrir o EngineRoom. A preparação das tarefas de importação foi adiada para depois da primeira renderização. ([#109](https://github.com/PedrFelip/EngineRoom/pull/109))

## [3.1.0](https://github.com/PedrFelip/EngineRoom/compare/v3.0.0...v3.1.0) (2026-12-01)


### Funcionalidades

* **desktop:** add in-app updates and organize Stockfish sessions ([aaf4414](https://github.com/PedrFelip/EngineRoom/commit/aaf441422cefbedfd4d6749778daafd829279379))
* **play:** add local games against Stockfish ([01a4e74](https://github.com/PedrFelip/EngineRoom/commit/01a4e7452152dead9611cce6893da27bb3e73294))
* **play:** refine Stockfish games and desktop controls ([7405462](https://github.com/PedrFelip/EngineRoom/commit/7405462de4ef1f9fea278a928a42ec96299db69c))
* promote EngineRoom 3.1 changes to main ([c1e54e1](https://github.com/PedrFelip/EngineRoom/commit/c1e54e1b77feda925be930c55ec8a16a8d0f5826))


### Correções

* **board:** improve legal move contrast ([f1df9c6](https://github.com/PedrFelip/EngineRoom/commit/f1df9c6a48ac47f4442af58753c8aef71ad98f12))
* **packaging:** make the AppImage launcher executable for all users ([df49f6d](https://github.com/PedrFelip/EngineRoom/commit/df49f6d3e2e4bdaeb27425ae4ae2e72cae261622))

## [3.0.0](https://github.com/PedrFelip/EngineRoom/compare/v2.3.4...v3.0.0) (2026-11-28)


### ⚠ BREAKING CHANGES

* replace Tauri desktop with Rune

### Funcionalidades

* **experimental:** add EngineRoom branding to Rune ([69c76c8](https://github.com/PedrFelip/EngineRoom/commit/69c76c82769be1d2a36f9297c9b2ee6a8cdd3c01))
* **experimental:** default Rune reviews to the shared native scheduler ([16cfa00](https://github.com/PedrFelip/EngineRoom/commit/16cfa00c0613b7eb59ae096d25c5a9f11536ba94))
* **experimental:** empacota AppImage e instalador Windows do Rune ([#77](https://github.com/PedrFelip/EngineRoom/issues/77)) ([2289f28](https://github.com/PedrFelip/EngineRoom/commit/2289f285f22dc7ad72ceec88ebf4fbf52a1453e2))
* **experimental:** export annotated PGN from Rune reviews ([6dcc71e](https://github.com/PedrFelip/EngineRoom/commit/6dcc71eb3bbe58e1c8d6b64174861097ee9710ef))
* **experimental:** export annotated PGN from Rune reviews ([#96](https://github.com/PedrFelip/EngineRoom/issues/96)) ([a9f701a](https://github.com/PedrFelip/EngineRoom/commit/a9f701af851acc7b66d94fa2198872eb6d8589c2))
* **experimental:** organiza sessões em pastas reordenáveis no Rune ([2c341c7](https://github.com/PedrFelip/EngineRoom/commit/2c341c795966d16633880cf2014234dab39f5720))
* **experimental:** organiza sessões em pastas reordenáveis no Rune ([7b4aa52](https://github.com/PedrFelip/EngineRoom/commit/7b4aa526c821e7f82a943663d74061f8249f5412))
* **experimental:** WIP frontend desktop com Rune ([#76](https://github.com/PedrFelip/EngineRoom/issues/76)) ([e213b1a](https://github.com/PedrFelip/EngineRoom/commit/e213b1aa3f050eb787636a5e4d2c36039e6a33f7))
* migrate EngineRoom desktop to Rune ([71dc270](https://github.com/PedrFelip/EngineRoom/commit/71dc2703eda107819d44d290a60a32cc30132b0b))
* replace Tauri desktop with Rune ([00682b4](https://github.com/PedrFelip/EngineRoom/commit/00682b4b1d759824a8bf83a52ede0bebe146db04))
* **rune:** accept --no-cache as a cache bypass alias ([cdf54b5](https://github.com/PedrFelip/EngineRoom/commit/cdf54b59f7b720d57df878ec968e99bfd14801bd))
* **rune:** add opt-in native live review scheduler ([4593646](https://github.com/PedrFelip/EngineRoom/commit/4593646fbf9a665e0abe8360d5fd0949c7393ee4))
* **rune:** capture coherent checkpoints during automatic searches ([fabe1e6](https://github.com/PedrFelip/EngineRoom/commit/fabe1e6d511f7fbf9ec114c178a5d122c4bc51ff))
* **rune:** default to native scheduler and add opt-in cache bypass ([03dcb3a](https://github.com/PedrFelip/EngineRoom/commit/03dcb3a5ff655a68178eabb713f06137fc51f680))
* **rune:** model contextual search and decision evidence ([0c3af6b](https://github.com/PedrFelip/EngineRoom/commit/0c3af6b26f7cd02484f18cc93a566ce1decfd6b5))
* **rune:** size engine resources from host CPU and memory ([bc0efe5](https://github.com/PedrFelip/EngineRoom/commit/bc0efe5501f276adc06e46d7cd27457aab066231))
* **rune:** use contextual Stockfish evidence in native reviews ([c97e70e](https://github.com/PedrFelip/EngineRoom/commit/c97e70ef278b4893e5c4d28b107aca91f4d24630))


### Correções

* **experimental:** keep review cleanup responsive and recover failed saves ([9f73a39](https://github.com/PedrFelip/EngineRoom/commit/9f73a393628d09fddeb588593f9c6e4dfb49cb50))
* **experimental:** prevent sidebar folder drag, input, and preference bugs ([#88](https://github.com/PedrFelip/EngineRoom/issues/88)) ([03225e0](https://github.com/PedrFelip/EngineRoom/commit/03225e0057a1c51b77e4ea39111de6422b7fc3eb))
* **rune:** ignore bound updates when collecting checkpoints ([f8cd9ae](https://github.com/PedrFelip/EngineRoom/commit/f8cd9aebf2a1bcee07c739798feb3127d83734d6))
* **rune:** preserve stronger time entries in the SQLite cache ([b3c30c9](https://github.com/PedrFelip/EngineRoom/commit/b3c30c9ac993a74d6409a726c1356d27e2153ce7))
* **rune:** reuse scheduler evidence across equivalent positions ([c2a77c4](https://github.com/PedrFelip/EngineRoom/commit/c2a77c4a015bc358b91c6e23f0eee7dc11920efb))
* **rune:** unpack packed target keys in flat selection ([2e9a00c](https://github.com/PedrFelip/EngineRoom/commit/2e9a00cd15bfa1344c3fe8f3b696739774b21cbe))


### Desempenho

* **experimental:** add deterministic partial-cache and resume benches ([#83](https://github.com/PedrFelip/EngineRoom/issues/83)) ([4fa0981](https://github.com/PedrFelip/EngineRoom/commit/4fa09813e97673acdea4093dc99c77c751616427))
* **experimental:** add deterministic review-session Strobe cases ([b7c0122](https://github.com/PedrFelip/EngineRoom/commit/b7c0122a82b60e1dc203b901992aba2bb50e7776))
* **experimental:** indexa alvos adaptativos e linhas MultiPV ([b91e827](https://github.com/PedrFelip/EngineRoom/commit/b91e827a3111d5b94b0dfb0b75d9e3e10eae2c3a))
* **experimental:** usa índices na sidebar e no lookup de análises ([269f00d](https://github.com/PedrFelip/EngineRoom/commit/269f00d45ecdbe9070c55ecb8e4b57a3a04a969a))
* **rune:** benchmark automatic reviews with Stockfish ([1ee4c84](https://github.com/PedrFelip/EngineRoom/commit/1ee4c8437396960bd36c2a363d0dd79c3150bf14))
* **rune:** benchmark review schedulers with a simulated engine ([dcf6f74](https://github.com/PedrFelip/EngineRoom/commit/dcf6f74e6a77b6cbf300226a0bb85fc93c3c6d60))
* **rune:** compact review domain collections ([552575b](https://github.com/PedrFelip/EngineRoom/commit/552575b9dbd2a793958c4c0a2488a509b67f1698))
* **rune:** defer UCI PV allocations and avoid duplicate PGN preview replay ([4457a0a](https://github.com/PedrFelip/EngineRoom/commit/4457a0a3da06b5c5d88b8c2824ffb2621180451e))
* **rune:** fuse scoring accumulators and pack adaptive target keys ([f3e4af8](https://github.com/PedrFelip/EngineRoom/commit/f3e4af8a3f430a22779515621742f1b865d18e1f))
* **rune:** intern dense FenId slots and flatten scheduler evidence ([6beb347](https://github.com/PedrFelip/EngineRoom/commit/6beb3474c876d37679cfc012f811715b0bc3b8a6))
* **rune:** measure adjacent triage latency with Stockfish ([027fc2c](https://github.com/PedrFelip/EngineRoom/commit/027fc2c70e843381ffea969ed30d463f0d43139d))
* **rune:** take the next ready triage position from the queue ([7291415](https://github.com/PedrFelip/EngineRoom/commit/72914151eb7fd5a17f2165f92603bf73f3ffe7e0))
