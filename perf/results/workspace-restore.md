# Restauração do workspace e estatísticas do SQLite

`restore_metrics_workspace`, em release: revisões completas de 80
meios-lances. Mediana de cinco execuções intercaladas de cada versão.

| Sessões | Carga antes | Carga depois | Interface antes | Interface depois | Pico de memória |
|---:|---:|---:|---:|---:|---:|
| 1 | 0,80 ms | 0,74 ms | 26 µs | 1 µs | 0,29 → 0,25 MB |
| 8 | 5,42 ms | 2,68 ms | 208 µs | 1 µs | 2,2 → 1,6 MB |
| 32 | 21,3 ms | 8,6 ms | 824 µs | 6 µs | 8,9 → 5,6 MB |
| 100 | 66,1 ms | 25,4 ms | 3,0 ms | 13 µs | 27,7 → 17,5 MB |

"Carga" roda na thread de armazenamento. "Interface" é `restore_workspace`.
Os números não incluem abrir a janela nem iniciar o backend.

## Mudanças

- A restauração consome o documento em vez de clonar cada revisão. Só a
  importação do JSON antigo ainda faz uma cópia, para semear o banco.
- A decodificação e a validação usam até quatro threads, preservam a ordem e
  informam o primeiro erro na ordem das sessões.
- `available_parallelism()` só é chamada com duas ou mais sessões. No Linux
  ela lê arquivos de cgroup, e isso anulava o ganho em workspaces pequenos.
- As estatísticas usam `OCTET_LENGTH`, que não lê o conteúdo dos JSONs.
  Com 1.003 partidas e 133 MB, a consulta foi de 62,5 ms para 1,1 ms. O total
  agora é em bytes; antes contava caracteres.

## Descartado

- Trocar a paginação do histórico por comparação de tuplas: menos de 0,11 ms
  de diferença em 1.003 partidas.
