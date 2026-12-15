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

## Revalidação após a simplificação do `State`

Em 14/12/2026, a mesma medição rodou de novo no mesmo hardware, com o diretório do benchmark no SSD do worktree e outros builds em paralelo na máquina. Cada célula é a mediana de três execuções. A coluna `e110a16` mede o caminho incremental do #138. A coluna seguinte mede o código desta mudança.

| Sessões | Captura `e110a16` → atual | Commit JSON legado → `e110a16` → atual | Poll atual |
| ---: | ---: | ---: | ---: |
| 10 | 28,9 µs → 27,7 µs | 2,98 ms → 7,82 ms → 7,30 ms | 16 ns |
| 50 | 27,4 µs → 27,4 µs | 6,08 ms → 8,75 ms → 7,94 ms | 19 ns |
| 100 | 27,5 µs → 27,0 µs | 9,65 ms → 7,91 ms → 7,99 ms | 16 ns |

A captura e o poll não mudaram. A regressão de commit em workspaces pequenos foi reproduzida. No código atual, cada commit SQLite custa 2,4 vezes a gravação do JSON inteiro com 10 sessões e 1,3 vez com 50 sessões. Com 100 sessões, os dois ficam empatados. As razões variam entre execuções e devem ser lidas como ordem de grandeza. O commit roda no worker, no máximo uma vez por segundo, e não bloqueia a UI. Essa diferença vem da sincronização `EXTRA` do SQLite e não foi alterada aqui.

### Interações de visualização

Antes desta mudança, qualquer escrita por `selected_square_mut`, `compact_panel_mut` ou `current_mut` marcava a partida inteira para o checkpoint seguinte. Isso valia também para a limpeza da seleção ao voltar para Play. A partida nunca salva esses campos, mas era serializada de novo a cada janela de um segundo em que o usuário só selecionava casas.

O teste ignorado `view_interaction_write_bench` mede 100 checkpoints com seleção de casas e retornos a Play. Ele captura as alterações a cada passo e ignora a janela de um segundo. No uso real, o limite é uma captura por janela:

| Sessões | `e110a16` | Atual |
| ---: | ---: | ---: |
| 10 | 100 partidas capturadas, 18.100 bytes | 0 capturas |
| 50 | 100 partidas capturadas, 18.200 bytes | 0 capturas |

A partida da medição não tem lances. Em partidas longas, cada captura cresce com a lista de lances. Agora cada transição de `BoardView` informa se mudou um campo salvo. Revisões salvam orientação, seleção, promoção e lista compacta. Partidas salvam orientação e promoção. Os setters de aba, candidato, perfil, profundidade e tempo manual só marcam a revisão quando o valor muda. A busca ao vivo, a pausa ou retomada da reprodução sem mudança de cursor, seleção ou candidato, a nova tentativa de lance ou de auxílio e uma resposta do motor recusada também não marcam a sessão, porque só alteram campos não salvos.

### Limites de durabilidade

- Uma alteração fica só na UI até o envio do checkpoint seguinte, agendado para no máximo um segundo depois. O envio também espera a confirmação do checkpoint anterior, e a alteração só fica durável após o commit no worker. Um encerramento abrupto (sinal fatal, queda de energia ou travamento) perde essa janela. O teste `edits_inside_the_checkpoint_window_survive_only_a_flush` reproduz o caso: sem flush, a reabertura mostra o checkpoint anterior. Fechar ou sair pela janela chama `flush_workspace`, que espera o commit.
- Uma falha no flush ao fechar aparece apenas no `stderr`. O aplicativo encerra mesmo assim, e o usuário fica com o último checkpoint confirmado.
- Se o worker do gravador parar, o checkpoint não enviado fica guardado e a UI mostra "Gravador de sessões indisponível.". Novos checkpoints deixam de ser enviados até o flush de encerramento, que também falha com o worker parado. As alterações dessa sessão ficam só em memória.
- O rascunho de Configure não é salvo, mesmo com flush. Só o texto do PGN sobrevive. Se o workspace reabre em Configure, ou em Settings aberto a partir de Configure, a prévia é reconstruída desse texto, sem a orientação do tabuleiro nem o avatar de uma importação do Chess.com.
- Grupos e pastas seguem o checkpoint do workspace, não o `preferences.json`. Uma edição de pasta que já chegou às preferências, mas ainda não ao SQLite, é descartada na reabertura, porque o SQLite tem precedência.
- Se `workspace.sqlite3` estiver ilegível, a abertura não volta automaticamente ao JSON legado. Para restaurar uma cópia do JSON, é preciso remover ou renomear o banco manualmente.
- Com falhas persistentes de disco, o worker refaz a tentativa com intervalos de até 30 segundos. Um encerramento abrupto nesse período perde todas as alterações ainda não confirmadas.
