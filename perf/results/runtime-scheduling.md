# Runtime: concorrência, cancelamento e agendamento

Sete rodadas intercaladas de `runtime_metrics` em release, com
`engineroom-metrics`. Mesma máquina, base e versão nova alternando a ordem.

| Caso | Campo | Antes | Depois |
|---|---|---:|---:|
| `progress-backlog-8` | p50 | 25,96 ms | 9,24 ms |
| `progress-backlog-8` | p95 | 27,45 ms | 10,19 ms |
| `live-cancel` | p50 | 7 µs | 6 µs |
| `close-searching` | p50 | 19 µs | 16 µs |
| `shutdown-8-searching` | p50 | 275 µs | 281 µs |
| `shutdown-8-searching` | p95 | 331 µs | 375 µs |

`progress-backlog-8` é um teste de carga: oito sessões publicam cerca de 1/8
a mais que o limite da fila enquanto a interface não consome eventos. Só ele
mostra ganho claro. As diferenças de poucos microssegundos são ruído ou
irrelevantes. As profundidades de fila não mudaram.

A medição antecede a contenção de panic em `session.rs`, que não participa
de `progress-backlog-8`.

## Invariantes

- O fechamento sinaliza todas as buscas antes de aguardar qualquer uma.
- No encerramento, o histórico descarta leituras pendentes e mantém escritas.
- Uma tarefa libera sua chave antes de publicar o resultado.
- Abrir e fechar uma sessão registram e enfileiram sob a mesma trava.
- Um panic na sessão publica um único erro fatal e libera o ID.
- `CancelLive` exige um `request_id` maior que o da análise em execução.
