<div style="text-align: center;"><img src="docs/brand/engineroom-icon.svg" alt="Ícone do EngineRoom" width="80" height="80"></div>

# EngineRoom

Revise partidas de xadrez localmente com Stockfish 19. Importe um arquivo PGN,
cole uma partida ou busque partidas públicas no Chess.com. Escolha um perfil
automático ou configure a análise manual e navegue pelos lances, avaliações,
classificações e variações no tabuleiro.

O histórico e o cache de posições ficam no computador. A busca no Chess.com
exige internet. Use **Mais partidas** para consultar partidas mais antigas.
A lista mantém até 100 partidas por vez, e os filtros de jogador, ritmo e
resultado se aplicam a esse intervalo. A análise da partida é local.

Em **Revisar**, a última lista de até 50 partidas fica guardada no computador e
reaparece sem usar a internet; **Atualizar** busca as mais novas e **Esquecer
usuário** apaga a lista. Clique em uma partida para vê-la no tabuleiro; clique duas
vezes, ou aperte `Enter` com ela selecionada, para analisar.

## Puzzles

Abra **Puzzles** para treinar com 100 mil exercícios offline da
[base aberta do Lichess](https://database.lichess.org/#puzzles) (CC0).
Na primeira abertura, o app prepara a seleção incluída no instalador.
Ao abrir Puzzles, verifica a versão em segundo plano uma vez por dia,
após uma consulta bem-sucedida. Se houver mudanças, lê até 32 MiB do
arquivo compactado para renovar os 100 mil exercícios. Uma falha mantém
a seleção anterior. Bibliotecas importadas e a base completa só mudam
por ação do usuário.

A tela inicial mostra seu rating e a curva dos últimos 30 dias, o puzzle diário, os
acertos da semana, o nível e os temas:

- **Treino adaptativo** (tecla `1` ou `Enter`) começa ou continua de onde parou.
- **Puzzle diário** (tecla `2`) escolhe um exercício entre 1200 e 1800 por dia
  local, quando a biblioteca tem essa faixa. Ele fica salvo e não muda se a
  biblioteca for trocada. Só a primeira tentativa vale rating e XP.
- **Treinar por tema** oferece garfo, cravada, mates, finais e outros temas que a
  biblioteca tiver. Vale XP, meta e dias seguidos, mas não muda o rating, porque
  saber o tema já é uma dica.
- **Esta semana** mostra os acertos de cada dia e a meta diária: 5, 10, 20 ou 30.
- **Níveis** vêm do XP total. O primeiro exige 500 XP e cada um pede 250 a mais.
- **Ver recordes** abre os recordes pessoais e os totais, que são calculados das tentativas já gravadas, inclusive as
  anteriores a esta versão.

Durante o treino, use `H` para dica, `S` para solução, `N` ou `Enter` para o próximo,
`R` para rever os lances, `F` para virar o tabuleiro, `A` para o avanço
automático e `Esc` para cancelar a promoção, limpar a seleção ou voltar ao início
de Puzzles, um nível por vez. Na promoção, `1` a `4` escolhem dama, torre,
bispo ou cavalo. Trocar de modalidade preserva o puzzle de cada uma.

A seleção acompanha o rating de puzzles e evita os últimos 100 exercícios, inclusive entre sessões,
quando há opções suficientes. Resolva sem errar para ganhar 100 XP e até
50 XP de velocidade. O tempo-alvo é de 15 segundos por lance seu.
O primeiro erro, pedido de dica ou uso de **Ver solução** registra uma única
derrota. **Dica** mostra a peça e **Destino** indica a casa. **Tentativas**
exibe o histórico local a partir desta versão. Ative **Avançar ao acertar**
para continuar automaticamente após 1,5 segundo durante a sessão. O relógio pausa
ao sair da página.

- **Baixar base completa** prepara a biblioteca completa em segundo plano. Mantenha
  o aplicativo aberto até o fim. É possível continuar treinando ou cancelar.
- **Importar arquivo** aceita CSV com cabeçalho do Lichess, também em
  formato Zstandard (`.csv.zst`). A importação substitui a biblioteca inteira.
- **Verificar atualização** consulta o Lichess sob demanda. Quando o ETag
  continua igual, o servidor dispensa o download. Se mudou, a nova versão
  é baixada, validada e indexada antes da troca. Reserve espaço para as duas
  versões durante a atualização.

A biblioteca (`puzzles.sqlite3`) e o progresso (`puzzle-progress.sqlite3`)
ficam separados no diretório de dados. O backend acessa os dois em uma fila
própria e termina de salvar as tentativas pendentes ao fechar o aplicativo.
O primeiro lance do CSV é do adversário. A sessão usa as respostas gravadas e
aceita qualquer mate imediato.

## Executar

Instale Rust estável, Node.js e as bibliotecas nativas de áudio, X11/Wayland e
Vulkan. Na raiz do repositório, execute:

```sh
node scripts/fetch-stockfish.mjs
cargo run --locked
```

O downloader instala Stockfish 19 em `binaries/`. O aplicativo distribuído
inclui o motor. É possível apontar `ENGINE_ROOM_STOCKFISH` para outro executável
durante o desenvolvimento.

### Desenvolvimento com Rune CLI

Depois de baixar o Stockfish, instale o [Rune CLI](https://github.com/anomalyco/rune/tree/dev/crates/rune-cli)
na revisão do projeto. Na raiz, com Bash e Python 3.11 ou superior, execute o bloco de instalação
na primeira vez e sempre que a revisão do Rune mudar.

```sh
rev=$(python3 -c 'import tomllib; print(tomllib.load(open("Cargo.toml", "rb"))["dependencies"]["rune"]["rev"])')
cargo install --locked --git https://github.com/anomalyco/rune --rev "$rev" rune-cli
```

Para habilitar hot reload no Linux ou macOS, instale também o Rust nightly
e a versão do Dioxus CLI compatível com esta revisão do Rune.

```sh
rustup toolchain install nightly --profile minimal
cargo install dioxus-cli --version 0.7.10 --locked
rune doctor
rune dev
```

O [rune.toml](rune.toml) usa o modo automático. Com o `dx` 0.7.10, edições
compatíveis em corpos de funções de `crates/engineroom-rune/src/components/`
são aplicadas sem reiniciar o processo. Mudanças estruturais ou fora dessa
pasta reiniciam o aplicativo e podem descartar estado em memória.

Use `rune dev --mode hot` para exigir hot reload. Sem o `dx` compatível ou
no Windows, `rune dev` usa recompilação e reinício. Para conferir uma tela
sem abrir a janela, force esse modo e passe os argumentos depois de `--`.

```sh
mkdir -p target/rune
rune dev --mode restart -- --snap target/rune/home.png --tree target/rune/home.json --scale 1
```

Nesta revisão, `rune check`
exige também o patch de `sctk-adwaita`, que fica fora do grafo com
`wayland-csd-frame` desativada. Valide as revisões com
`cargo test --locked -p engineroom-rune rune_pin_and_patches_stay_consistent_and_used`.

### Instalar com Nix

O repositório é um flake para Linux x86_64. Com `nix-command` e `flakes`
habilitados, execute sem instalar ou adicione ao seu perfil:

```sh
nix run github:PedrFelip/EngineRoom
nix profile install github:PedrFelip/EngineRoom
```

O Nix baixa o AppImage da última release e extrai o aplicativo e o Stockfish 19,
sem compilar. Atualize com `nix profile upgrade engineroom`; a atualização
interna do app fica desativada.

No NixOS, adicione o flake às entradas e o pacote à configuração:

```nix
{
  inputs.engineroom.url = "github:PedrFelip/EngineRoom";

  outputs = { nixpkgs, engineroom, ... }: {
    nixosConfigurations.meu-host = nixpkgs.lib.nixosSystem {
      system = "x86_64-linux";
      modules = [
        ({ pkgs, ... }: {
          environment.systemPackages = [
            engineroom.packages.${pkgs.stdenv.hostPlatform.system}.default
          ];
        })
      ];
    };
  };
}
```

O app desenha com Vulkan. No NixOS, mantenha `hardware.graphics.enable = true`.
Em outras distribuições, se o driver do sistema não carregar, use
[nixGL](https://github.com/nix-community/nixGL).

## Começar um estudo e buscar

**Início** retoma a última sessão, mostra a meta e o puzzle do dia e as três revisões
mais recentes, com a posição final e os lances para treinar. Também tem o mesmo campo de **Revisar**: cole um PGN,
solte um arquivo ou digite um usuário do Chess.com. A busca no Chess.com só
acontece depois de confirmar.

**Ctrl+K** (⌘K no macOS) abre a busca em qualquer tela: sessões abertas, revisões
salvas e ações como nova partida, tema ou configurações. Acentos e maiúsculas
não fazem diferença. O nome digitado no **Histórico** também é procurado em todas
as revisões salvas. Os demais atalhos estão em **Configurações → Atalhos**.

## Treinar e exportar

Em cada revisão, escolha o jogador (Brancas ou Pretas) em **Lances** ou no
**Resumo**. Uma importação do Chess.com reconhece o seu usuário quando ele
corresponde a um único jogador; antes de uma escolha, o jogador sugerido segue
a orientação do tabuleiro. A escolha fica salva com a revisão.

**Treinar** propõe até cinco lances críticos desse jogador. O tabuleiro começa
antes do lance anterior do adversário, anima esse lance e esconde linhas,
avaliações e o lance jogado. Na posição do desafio, uma única busca
do Stockfish compara a tentativa, o melhor lance e o lance da partida.
Lances que encerram a partida são avaliados sem busca. É possível tentar de novo, revelar a melhor
linha (`S`), pular (`P`), avançar (`N`), percorrer a linha com as setas e abrir o
momento na revisão. Ctrl+Alt+B mostra ou oculta o painel à direita. O treino
nunca altera a navegação, as variações ou o tabuleiro da revisão.

O **Resumo** exporta o PGN anotado com uma política: **Padrão** marca erros e
erros graves com a alternativa do motor; **Coach** e **Worksheet** são scripts
Luau incluídos; **Personalizado** usa um arquivo `.luau` local, com acesso
opcional às linhas do motor. Worksheet nunca recebe a linha do motor.
**Visualizar anotações** mostra o resultado antes de salvar, e o arquivo
exportado é idêntico à prévia. Os scripts rodam isolados no backend, sem acesso
a arquivos ou rede; a API está em
[`crates/engineroom-backend/src/export/luau/API.md`](crates/engineroom-backend/src/export/luau/API.md).

## Jogar contra Stockfish

A navegação **Jogar contra Stockfish** abre uma partida local, sem relógio, com
rating entre **1320 e 3190 Elo** e escolha de brancas, pretas ou cor aleatória.
A força usa `UCI_LimitStrength` e `UCI_Elo` do Stockfish; é uma estimativa do motor,
sem equivalência direta ao rating do Chess.com. O executável é resolvido
pelos mesmos caminhos da análise nativa.

A navegação usa glifos próprios e distintos: **Jogar** mostra um robô com antena, e **Revisar** uma lente sobre uma linha de análise. A navegação usa a [família de ícones original](docs/iconography.md) com transições entre contorno e preenchimento e animações breves ao passar o ponteiro. O movimento reduzido desativa as transições e as animações dos ícones. Eles
aparecem na barra lateral, na barra recolhida e nas listas de sessões, para que
partidas e análises não se confundam. O formulário oferece quatro níveis de
força como atalho, mantendo o slider para ajuste fino em 10 Elo. Durante a
partida, o painel mostra um ponto de estado (sua vez, motor pensando ou
encerrada); consultar um lance anterior destaca um
atalho para voltar à posição atual, e o fim da partida mostra o resultado antes
de **Revisar partida**.

Antes de começar, é possível ativar **Barra de avaliação** e **Feedback dos lances**.
Ambos começam desligados e ficam fixos por partida, inclusive ao reabrir a sessão.
As ajudas usam avaliações preliminares de 250 ms com força completa, independentes
da dificuldade do adversário. As ajudas analisam apenas a partida visível e são canceladas ao sair dela ou jogar;
os lances pendentes do adversário têm prioridade. Cada pedido avalia uma posição e libera o motor,
priorizando a posição consultada e o último lance, sem recalcular todo o histórico
ao reabrir. Em caso de falha, **Tentar novamente as ajudas** preserva os resultados
já obtidos e retoma a análise. Sessões antigas fora dessa faixa são reabertas no Elo nativo mais próximo. A revisão final continua disponível com ou sem ajudas.

**Modos especiais** oferece **Busca pelo empate**: com regras normais de xadrez,
o adversário escolhe a avaliação mais próxima de 0,00, mesmo abrindo mão de
vantagem. Não há controle de Elo. Cor e ajudas são escolhidas antes de iniciar;
o objetivo acompanha a identificação do adversário e a sessão salva.

A cada turno, Stockfish analisa todos os lances legais com MultiPV por 1,5 s,
usando um thread e 32 MiB. A escolha usa a última profundidade em que todos os
candidatos receberam uma avaliação exata, evitando misturar uma iteração parcial
com a anterior. Empates na distância a zero têm desempate determinístico por UCI.
É uma busca limitada: **não garante empate** nem equilíbrio contra qualquer jogada.
Falhas de avaliação aparecem como erro com opção de tentar novamente.
O adjudicador compartilhado com a partida normal ainda encerra automaticamente
por repetição tripla ou 50 lances; a distinção entre reclamar empate e os limites
automáticos FIDE (cinco repetições/75 lances) permanece pendente.

O tabuleiro aceita cliques e arraste, roque, en passant e escolha de promoção.
Xeque-mate, afogamento, material insuficiente, repetição tripla e a regra dos
50 lances encerram a partida; também é possível desistir. **Analisar partida**
abre a configuração da revisão com o PGN e o resultado da partida jogada.
Cada partida aparece junto das análises em **Sessões abertas**. É possível abrir
várias partidas, alternar entre elas, consultar os lances anteriores e voltar à
posição atual para continuar jogando. Cor, orientação, posição consultada e
promoção pendente são preservadas por sessão. O aplicativo salva as sessões no workspace local e reabre as partidas ao iniciar. Sua revisão é salva pelo fluxo normal de análise.

Sair da tela mantém o turno do Stockfish em andamento. A resposta atualiza a
partida de origem mesmo durante outra partida, análise ou configuração, sem
mover o cursor se o usuário estiver consultando um lance anterior. Desistir ou
fechar cancela somente a busca daquela partida; sair do aplicativo cancela todas
as tarefas e aguarda a limpeza dos processos.

O backend permite até dois grupos de Stockfish simultâneos (um em máquinas com
uma CPU disponível), compartilhados por partidas, análises e diagnósticos. Um
grupo pode conter os workers de uma revisão automática, dividindo seu orçamento.
As demais tarefas aguardam na fila do semáforo, preservando o estado da sessão.
O motor ao vivo divide o limite de threads disponíveis entre os grupos e limita
Hash a 512 MiB por grupo; partidas usam um thread e 32 MiB. Sessões ociosas liberam
seus processos para não bloquear a fila. Não há um processo por aba aberta.
As cenas `play`, `play-game` e `play-many` são determinísticas.

Teste opcional com o executável real:

```sh
ENGINE_ROOM_STOCKFISH=/caminho/para/stockfish cargo test -p engineroom-rune real_stockfish_returns_a_legal_move_at_rating_limits -- --ignored
```

A rodada de QA multicessão, os contratos e as limitações estão em [qa-multisession.md](qa-multisession.md).

## Benchmark de inicialização

O bench Strobe `perf/startup.bench.ts` compara a inicialização ansiosa (backend na
thread da interface antes do primeiro quadro) com a diferida (backend em paralelo,
numa thread separada), com workspace vazio e com 15 sessões restauradas, e também
cronometra o primeiro quadro desenhado (`ENGINE_ROOM_FIRST_FRAME`). A captura de
pixels do Strobe (`launch.painted`) não funciona em janela Wayland nativa neste
ambiente, por isso o marco vem do próprio aplicativo. O fixture de 15 sessões é
reproduzível:

```sh
ENGINE_ROOM_PERF_WORKSPACE=perf/data/workspace-15.json \
  cargo test -p engineroom-rune write_startup_fixture -- --ignored
bun install --cwd perf
./perf/node_modules/.bin/strobe bench perf/startup.bench.ts \
  --base eager --head deferred --check
```

## Verificar

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo test --workspace --locked
ENGINE_ROOM_STOCKFISH="$PWD/binaries/stockfish-$(rustc -vV | sed -n 's/^host: //p')" \
  cargo test --locked -p engineroom-rune real_stockfish -- --ignored --test-threads=1
./scripts/check-headless.sh
./scripts/check-responsive.sh
python -m unittest discover -s .github/scripts -p 'test_*.py'
cd .github/scripts && bun install --frozen-lockfile && bun run test
```

## Arquitetura

O workspace Rust separa o domínio de xadrez, a aplicação e suas portas de motor
e persistência, o transporte UCI, SQLite e a interface Rune. O aplicativo desktop
fica em `crates/engineroom-rune/src`, com seu manifesto na raiz.

Cada revisão aberta mantém sua partida, navegação, variantes, resultados e
análise ao vivo na própria entrada do workspace. A interface seleciona a
entrada por chave. Eventos de análise usam o identificador da sessão do motor,
inclusive quando outra partida está visível. O checkpoint grava a configuração
e o estado de visualização de cada entrada.

O módulo `engineroom_backend::runtime` gerencia o runtime Tokio e as tarefas
do motor. A bridge do Rune conecta os serviços nativos à janela. Sessões,
histórico, leitura de PGN e importação do Chess.com têm filas independentes.
As operações de histórico e manutenção usam as portas `GameHistory` e
`StorageManagement` da aplicação, implementadas pelo adaptador SQLite.

O cache considera profundidade alcançada, orçamento de tempo e número de linhas.
Sessões compartilham um acesso exclusivo ao motor e aguardam a limpeza dos
processos ao encerrar.

## Distribuição

As releases fornecem AppImage para Linux x86_64 e instalador NSIS para Windows
x86_64. O app verifica novas versões ao iniciar e mostra a atualização em
**Configurações → Sobre**. Veja [releases](docs/releases.md)
para o empacotamento e a automação.

## Licença

GPL-3.0-or-later. Veja [LICENSE](LICENSE) e os
[avisos de terceiros](THIRD_PARTY_NOTICES.md).
