# Iconografia do EngineRoom

A família original em `assets/engine-icons/` tem nove símbolos desenhados em
uma grade de 24 unidades: início, jogar, revisar, puzzles, histórico, puzzle
diário, meta, recordes e configurações. Há versões Outline, Solid e Two-Tone.
Os SVGs são vetores próprios do EngineRoom; não contêm assets de pacotes pagos.
Os Octicons sob licença MIT continuam disponíveis para ferramentas genéricas.

A navegação usa Outline inativo e Solid selecionado em um espaço fixo de 16 pt
(18 pt na barra recolhida). As camadas têm chaves estáveis e fazem
transições de 220 ms com easing. O ícone Início conserva o contorno e
anima apenas o preenchimento interno, evitando duas silhuetas simultâneas. Cards de treino usam Two-Tone no tom do tema. A área
interativa, foco, semântica e rótulos continuam com os controles do Rune Kit.

## Microinterações

| Ícone | Movimento |
| --- | --- |
| Início | Folha da porta abre e fecha dentro do batente imóvel |
| Jogar | Robô pisca |
| Revisar | Linha de análise se desenha dentro da lupa imóvel |
| Puzzles | Peça se encaixa |
| Histórico | Ponteiros giram para trás |
| Puzzle diário | Marcador de dia vira para o próximo |
| Meta | Flecha se aproxima do alvo |
| Recordes | Brilho pontual |
| Configurações | Engrenagem gira um dente |

Os clipes SVG/SMIL duram 240–360 ms, têm easing por segmento e são
amostrados a 60 Hz somente enquanto animam. O mesmo SVG permanece montado;
`AnimPlayback::play().once().restart(token)` usa um token por ícone. Sair
do hover deixa o clipe concluir naturalmente, e reentrar em menos de 400 ms
não o reinicia no meio. O ponteiro parado não dispara novas reproduções.
O estado selecionado permanece Solid (Início e Configurações também animam
nesse estado). A navegação não encolhe linhas ou labels. Com Movimento
reduzido, os clipes ficam no primeiro quadro e a seleção é instantânea. Não há loop contínuo, dependência de
animação externa, thread ou tick no estado da aplicação.

`engineroom-ui` verifica a área da imagem estática a 16 px, a classificação
de cada SVG animado pelo renderer real e a duração finita de todos os clipes.
O estado do hover é transitório; não faz parte das sessões ou preferências.
