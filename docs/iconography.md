# Iconografia do EngineRoom

A família original em `assets/engine-icons/` tem nove símbolos do app e cinco das
categorias de Configurações, desenhados em uma grade de 24 unidades. Os do app
são início, jogar, revisar, puzzles, histórico, puzzle diário, meta, recordes e
configurações, em Outline, Solid e Two-Tone. Os das categorias são preferências,
análise, atalhos, dados e sobre, só em Outline e Solid.
Os SVGs são vetores próprios do EngineRoom; não contêm assets de pacotes pagos.
Os Octicons sob licença MIT continuam disponíveis para ferramentas genéricas.

A navegação usa Outline inativo e Solid selecionado em um espaço fixo de 16 pt
(18 pt na barra recolhida). As duas camadas têm chaves estáveis e fazem
crossfade em 140 ms. Cards de treino usam Two-Tone no tom do tema. A área
interativa, foco, semântica e rótulos continuam com os controles do Rune Kit.

## Microinterações

| Ícone | Movimento |
| --- | --- |
| Início | A porta se ilumina e três raios aparecem sobre o telhado |
| Jogar | O peão inclina, salta e toca o chão com dois traços de impacto |
| Iniciar partida | A ponta recua, ganha uma haste e dispara para a direita |
| Revisar | O gráfico se desenha na lupa. Quando selecionada, a lupa varre a posição |
| Puzzles | A peça gira e encaixa no pino inferior |
| Histórico | Os ponteiros voltam uma volta inteira. O relógio sólido recua um passo |
| Puzzle diário | O marcador de hoje dá lugar ao próximo dia |
| Meta | A flecha recua e o impacto produz uma onda circular |
| Recordes | A taça sobe entre dois flashes alternados |
| Configurações | A engrenagem recua, gira um dente e trava |
| Preferências | Os dois controles deslizam em sentidos opostos e voltam |
| Análise | O núcleo do processador gira um quarto de volta e os pinos pulsam |
| Atalhos | As teclas são digitadas da esquerda para a direita, até a barra de espaço |
| Dados | Os discos se erguem e voltam a empilhar |
| Sobre | O ponto do "i" salta enquanto o anel se redesenha. Selecionado, o "i" balança |

Os clipes duram até 400 ms e usam `AnimPlayback::play().once().restart(token)`.
Entrar no controle inicia o gesto uma vez. Ao sair, o destaque muda imediatamente e o gesto termina em repouso.
Voltar durante o gesto mantém a reprodução em curso.
Na barra lateral, as camadas de contorno e preenchimento compartilham o início
do gesto durante a seleção. Com movimento reduzido, os ícones permanecem em
repouso e a troca de camada é instantânea.

Os testes de `engineroom-ui` amostram cada clipe a 16 px no Rune e verificam
que os pixels mudam em pelo menos três intervalos. Também verificam a duração
finita dos clipes e a cobertura dos ícones estáticos.
