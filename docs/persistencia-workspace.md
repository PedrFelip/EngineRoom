# Persistência incremental do workspace

Review e Play continuam donos dos dados de cada sessão. Uma lista de índices registra as sessões que receberam alterações desde o último envio. Fechamentos deixam registros de exclusão, e a remoção ajusta somente os índices pendentes. O poll compara metadados de tamanho fixo e consulta se há índices pendentes. Seleção, grupos, ordem visual e PGN podem mudar sem capturar as outras sessões.

O worker recebe as alterações agrupadas em janelas de até um segundo. Enquanto há uma gravação em curso, novas alterações ficam nos índices pendentes da UI. No SQLite, a atualização dos registros, das exclusões e dos metadados faz parte da mesma transação. O worker mantém alterações ainda não confirmadas em caso de falha e as combina com os envios seguintes. Sem novos envios, o retry começa após dois segundos e aumenta até 30 segundos. Um novo envio ou flush pode antecipar a tentativa. Fechar a janela solicita um flush, que aguarda o commit no worker. Uma falha persistente pode impedir o flush. O último checkpoint confirmado permanece disponível. Uma segunda instância com uma geração antiga recebe erro ao tentar gravar.

O worker restaura o workspace na abertura. Quando existe apenas `workspace.json`, a primeira gravação cria `workspace.sqlite3` em uma transação e deixa o JSON original disponível. As definições e o estado de expansão dos grupos passam a integrar o checkpoint junto com os vínculos das sessões. As preferências continuam fornecendo esses dados na abertura dos workspaces legados. Uma versão anterior que leia somente JSON verá o último workspace salvo nesse formato. Ao atualizar novamente, o aplicativo retoma o SQLite. Edições feitas durante o downgrade permanecem apenas no JSON.

O JSON mantido pela migração é um retrato histórico. A partir do primeiro commit, o SQLite contém as alterações novas. Se o banco estiver ilegível, o aplicativo mostra o caminho do arquivo e preserva os dados. A restauração de uma cópia do JSON legado recupera apenas o estado registrado naquele arquivo.

## Medição

```sh
ENGINE_ROOM_BENCH_DIR="$PWD" cargo test --locked -p engineroom-rune \
  checkpoint_poll_bench -- --ignored --nocapture --test-threads=1
```

Linux x86-64, Ryzen 5 3600X, SSD com Btrfs e Rust 1.98.1. O perfil de testes do projeto usa `opt-level = 1`. Cada cenário divide as sessões igualmente entre revisões concluídas do PGN de demonstração de 16 meios-lances e partidas com um lance. O benchmark muda o cursor de uma revisão em background. Ele mede separadamente 200 mil polls sem alterações, 200 capturas e 30 commits. Cada célula é a mediana das médias de três execuções.

A referência reproduz o caminho de `8844528` no mesmo executável. Ela reutiliza o hash do PGN durante o poll, captura o documento inteiro e escreve JSON em arquivo temporário com `sync_all` seguido de renomeação. O caminho incremental usa a captura e o commit de produção. A medição de gravação inclui serialização e sincronização com o disco. A coluna de bytes conta o JSON entregue ao gravador, sem páginas, índices, journal ou compressão do sistema de arquivos.

| Sessões | Poll antes → depois | Captura antes → depois | Commit antes → depois | Bytes de JSON antes → depois |
| ---: | ---: | ---: | ---: | ---: |
| 10 | 1,211 µs → 16 ns | 138,6 µs → 29,8 µs | 2,55 ms → 6,68 ms | 112.545 → 22.214 |
| 50 | 4,700 µs → 16 ns | 679,6 µs → 27,5 µs | 5,08 ms → 6,18 ms | 561.150 → 22.214 |
| 100 | 9,194 µs → 16 ns | 1.380,6 µs → 27,3 µs | 7,76 ms → 6,32 ms | 1.121.925 → 22.214 |

A 100 sessões, a captura na UI ficou cerca de 50 vezes mais rápida e o volume de JSON caiu 98%. Os commits pequenos ficaram mais caros neste ambiente. O SQLite confirma a transação com o journal e o nível de sincronização `EXTRA`, enquanto a referência sincroniza o arquivo temporário antes de renomeá-lo.

O benchmark isola a persistência e mede médias, sem estimar latência de frames, abertura ou migração. A captura ainda tem o tamanho do registro alterado, inclusive o resultado e as variações de uma revisão. PGNs maiores, outra combinação de sessões e outros sistemas de arquivos podem produzir valores diferentes.
