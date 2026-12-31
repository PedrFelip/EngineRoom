# Navegação e configurações do EngineRoom

A barra lateral deve responder a três perguntas de relance. Onde estou? Qual partida precisa de atenção? Como volto ao tabuleiro? Configurações é uma tarefa temporária e preserva a sessão de origem.

## Decisões de interface

| Necessidade | Evidência | Aplicação no EngineRoom |
| --- | --- | --- |
| Reconhecer destinos | O [GNOME HIG](https://developer.gnome.org/hig/patterns/nav/sidebars.html) recomenda ordenar pelo que é útil ao usuário. | Destinos estáveis no topo, sessões agrupadas abaixo e Configurações no rodapé. A barra recolhida mantém os comandos essenciais. |
| Encontrar uma partida | Na cena local `sessions-grouped`, o nome e o status dividiam a mesma linha. Em `play-many` há 15 partidas, mais do que cabem em 560 pt de altura. | Nome e status em linhas próprias, área reservada para fechar e rolagem até a sessão ativa. O custo é mostrar menos partidas por vez. |
| Localizar uma opção | O [VS Code](https://code.visualstudio.com/docs/configure/settings) documenta grupos e busca. O [macOS](https://support.apple.com/guide/mac-help/change-system-settings-mh15217/mac) separa categorias e controles. | Cinco categorias fixas. A busca de atalhos aceita ação ou tecla. Manter Ctrl+K para procurar sessões e ações. |
| Adaptar à largura | A [Microsoft](https://learn.microsoft.com/en-us/windows/apps/develop/ui/controls/navigationview) descreve as escolhas entre navegação superior e lateral. | Lista interna quando o painel comporta 800 pt. Em largura menor, categorias no topo. A área de conteúdo rola separadamente. |
| Interromper e voltar | O [padrão de diálogo da W3C](https://www.w3.org/WAI/ARIA/apg/patterns/dialog-modal/) orienta conter o foco e devolvê-lo ao fechar. | Fundo inativo, fechar visível, Esc e retorno à sessão. A confirmação destrutiva é dispensada antes da janela. |

## Verificação

As referências acima são documentais. Os tamanhos são decisões locais. As capturas e testes do Rune usam dados simulados e não substituem a observação de pessoas jogando.

Em cada tema, conferir a barra expandida e recolhida, uma pasta com nomes longos e uma partida fora da primeira página. Abrir Configurações durante uma revisão, trocar de seção, abrir o seletor de linhas e sair com Esc em etapas. Verificar a mesma posição e o foco ao voltar.

Em teste com usuários, medir o tempo e os erros para reencontrar uma sessão entre 15, alterar o som sem sair do lance e localizar um atalho pela tecla. Comparar o ganho de leitura da segunda linha com a rolagem adicional antes de oferecer uma opção de densidade.
