# Pesquisa de UX/UI: Linear, T3 Code e ChatGPT

Data: 23/12/2026. Continua [ui-moderna-2026-12.md](ui-moderna-2026-12.md), que
tratou de cantos e componentes. Aqui o assunto é a estrutura das telas.

## Método e limites

- Linear: textos e imagens oficiais. T3 Code: código aberto e documentação.
  ChatGPT: diretrizes, pacote público de componentes 0.2.2 e notas de versão.
- EngineRoom: sete cenas em 1440×900, com contagem na árvore de elementos.
- Ninguém foi entrevistado. Não usei Linear nem ChatGPT com uma conta.
- Das notas do ChatGPT, só as de 30/10 a 23/12/2026 foram lidas palavra por
  palavra. O fórum do Lichess recusou a leitura (403).
- Não achei estudo de 2026 com usuários experientes sobre densidade, nem sobre
  revisão de xadrez com iniciantes.

## O que a pesquisa com usuários mede

| Fonte | Método | Resultado | Para nós |
|---|---|---|---|
| [NN/g, menus escondidos, 2016](https://www.nngroup.com/articles/hamburger-menus/) | 179 pessoas, 6 sites | No desktop, navegação usada em 27% dos casos quando escondida e 48% quando visível; tarefas ao menos 39% mais lentas | Lateral visível e com nomes |
| [NN/g, interfaces planas, 2017](https://www.nngroup.com/articles/flat-ui-less-attention-cause-uncertainty/) | 71 pessoas, rastreio ocular | 22% mais tempo quando não fica claro o que é clicável | Calmo não pode virar apagado: ação principal preenchida |
| [Google, M3 Expressive, 2025](https://design.google/library/expressive-material-design-google-research) | 46 estudos, 18 mil pessoas; feito pelo próprio Google | Elementos-chave achados até 4× mais rápido. Trocar lista por capas sem texto e tirar rótulos piorou o uso | Uma ação grande por tela; manter rótulos |

Os dois primeiros são antigos e feitos em sites, então valem como direção.

Opinião de especialistas, sem medição:

- [NN/g, janeiro de 2026](https://www.nngroup.com/articles/state-of-ux-2026/):
  aparência bem-acabada já não diferencia um produto.
- [NN/g, outubro de 2025](https://www.nngroup.com/articles/liquid-glass/):
  vidro translúcido prejudica a leitura. Não adotar.
- [NN/g, 2024](https://www.nngroup.com/articles/ui-accelerators/): mostrar o
  atalho ao lado do comando; lista de atalhos é o último recurso.

## O que cada referência faz

**Linear** ([2026](https://linear.app/now/behind-the-latest-design-refresh),
[2024](https://linear.app/now/how-we-redesigned-the-linear-ui))

- "Don't compete for attention you haven't earned": lateral mais apagada, menos
  ícones e menores, abas compactas.
- Cabeçalhos iguais em todas as telas, com ações em lugares previsíveis.
- Cinza menos saturado; o conteúdo carrega a cor.

**T3 Code** ([código](https://github.com/pingdotgg/t3code))

- Conversas agrupadas por estado: fixadas, ativas, trabalhando, encerradas.
- Paleta de comandos reúne conversas, projetos, ajustes e temas.
- Barra superior de 52, coluna de 736 e raio de controle 8. No tema escuro,
  superfícies são branco a 3–4% e bordas, branco a 8%.

**ChatGPT** ([diretrizes](https://developers.openai.com/plugins/concepts/ui-guidelines),
[notas](https://help.openai.com/en/articles/6825453-chatgpt-release-notes))

- Um campo é o ponto de entrada. Em 14/12/2026 as abas Chat e Work foram unidas
  e a escolha do modelo foi para dentro dele.
- No máximo duas ações por cartão, poucos tamanhos de letra, sem rolagem dentro
  de cartão e cor de marca só em botões e destaques.
- Contraexemplo: um [relato de junho](https://www.popularai.org/p/chatgpt-sidebar-pinned-chats-gpts-projects-missing)
  critica a lateral que passou a misturar e recolher itens fixados.

Em comum: neutros quase sem cor, uma ação forte por tela, linhas compactas,
lateral que recua e um lugar único para procurar.

## Onde o EngineRoom está

1. **Início repete a lateral (alto).** As três sessões abertas aparecem na
   lateral e de novo na página. "Começar" repete Jogar, Revisar e Puzzles. São
   10 botões, 48 textos e cinco blocos, e as revisões recentes ficam cortadas.
2. **Começar uma revisão exige escolher o formato antes (alto).** Arquivo, Colar
   e Chess.com são abas, quando o conteúdo do campo já diz qual é.
3. **Não há busca global (alto).** Achar uma partida exige ir a Histórico. Os
   atalhos só estão listados em Configurações.
4. **Histórico mostra pouco (médio).** Cada partida ocupa 88 px, e Abrir,
   Reanalisar e excluir se repetem em todas as linhas.
5. **Nomes cortados na lateral (médio).** "Partida 1 · Stockf…" e "Jogador de
   branc…" não distinguem as sessões.
6. **Cabeçalhos diferentes (médio).** Páginas usam título de 24; a Revisão usa
   barra com divisória e tem outra barra no painel.
7. **Neutros esverdeados (baixo).** Cartões e fundo puxam para o verde e disputam
   com o tabuleiro e com o botão principal.

## Direções

- **A. Acabamento Linear:** mesmas telas, com linhas compactas, cabeçalho único e
  neutros mais limpos. Menor risco. Resolve 4 a 7; ficam 1 a 3.
- **B. Mesa de estudo (escolhida em 23/12/2026):** A, mais Início reorganizado, um campo que
  aceita PGN ou usuário do Chess.com, busca por Ctrl K e sessões soltas
  agrupadas por estado. Resolve os sete.
- **C. Só o tabuleiro:** lateral vira trilho e tudo acontece em volta do
  tabuleiro. Visual mais marcante, mas esconde a navegação, contra a evidência
  acima, e aperta as listas.

## Regras para a direção B

- "Continuar" segue como primeira ação de Início, a um clique.
- Lateral visível, com nomes. Pastas criadas pela pessoa continuam mandando; o
  agrupamento por estado vale só para sessões soltas.
- Ações de linha aparecem ao passar o mouse, ao focar pelo teclado e no menu de
  contexto. Abrir funciona com clique na linha.
- O campo nunca acessa a internet enquanto se digita, só ao confirmar.
- Lances, linhas da engine, gráfico e as abas Lances e Resumo permanecem.
- IBM Plex, verde da marca, tabuleiro e a regra de cantos 4/8/12 permanecem, para
  não virar cópia das referências.

## Como validar

Cinco jogadores, antes e depois: retomar uma partida, revisar um PGN colado, achar
uma revisão pelo nome e chegar ao pior erro. Medir conclusão, tempo e cliques.
