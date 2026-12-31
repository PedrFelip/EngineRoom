# Iconografia do EngineRoom

A família original em `assets/engine-icons/` tem nove símbolos desenhados em
uma grade de 24 unidades: início, jogar, revisar, puzzles, histórico, puzzle
diário, meta, recordes e configurações. Há versões Outline, Solid e Two-Tone.
Os SVGs são vetores próprios do EngineRoom; não contêm assets de pacotes pagos.
Os Octicons sob licença MIT continuam disponíveis para ferramentas genéricas.

A navegação usa Outline inativo e Solid selecionado em um espaço fixo de 16 pt
(18 pt na barra recolhida). As duas camadas têm chaves estáveis e fazem
crossfade em 160 ms. Cards de treino usam Two-Tone no tom do tema. A área
interativa, foco, semântica e rótulos continuam com os controles do Rune Kit.

## Microinterações

| Ícone | Movimento |
| --- | --- |
| Início | Porta entreabre |
| Jogar | Robô pisca |
| Revisar | Linha de análise se desenha dentro da lupa imóvel |
| Puzzles | Peça se encaixa |
| Histórico | Ponteiros giram para trás |
| Puzzle diário | Marcador de dia vira para o próximo |
| Meta | Flecha se aproxima do alvo |
| Recordes | Brilho pontual |
| Configurações | Engrenagem gira um dente |

Os clipes SVG/SMIL duram 240–360 ms e são controlados com
`AnimPlayback::play().once().restart(token)`. Apenas entrar no hover inicia
uma reprodução; o ponteiro parado não a reinicia. Ao sair, o ícone volta ao
primeiro quadro. O estado selecionado permanece Solid (a engrenagem também
pode girar nesse estado). Com Movimento reduzido, os clipes ficam no primeiro
quadro e o crossfade é instantâneo. Não há loop contínuo, dependência de
animação externa, thread ou tick no estado da aplicação.

`engineroom-ui` verifica a área da imagem estática a 16 px, a classificação
de cada SVG animado pelo renderer real e a duração finita de todos os clipes.
O estado do hover é transitório; não faz parte das sessões ou preferências.
