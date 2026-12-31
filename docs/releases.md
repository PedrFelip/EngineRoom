# Releases

O EngineRoom distribui AppImage Linux x86_64 e NSIS Windows x86_64. As
atualizações são verificadas ao iniciar e podem ser consultadas manualmente em
**Configurações → Sobre**. O EngineRoom só oferece uma versão estável mais
recente com pacote compatível e SHA-256 fornecido pela API do GitHub.

O download começa ao clicar em **Baixar** e pode ser cancelado. A instalação
requer confirmação depois da verificação do arquivo. No Linux, o AppImage deve
estar em um diretório gravável para poder ser substituído. No Windows, o app
fecha, executa o NSIS em modo silencioso e só reabre após confirmar a nova
versão. Também é possível atualizar manualmente
baixando os instaladores na página da release.

## Desenvolvimento e promoção

Use branches com títulos Conventional Commit e PRs para `develop`, com squash
merge. Promova `develop` para `main` com merge commit. Preserve o histórico
ao aceitar a sincronização automática de `main` para `develop`. Hotfixes
podem direcionar PRs para `main`.

O Release Please mantém a versão do pacote raiz, o workspace, `Cargo.lock` e
o changelog. O merge de seu PR cria uma tag e um draft. O workflow executa os
checks no commit imutável, constrói ambos os instaladores e publica somente se
todos os jobs passarem. O AppImage também é executado em Ubuntu 24.04 depois
do build no Ubuntu 22.04. A publicação é seguida pela sincronização de branches.
O gate terminal `CI passed` exige sucesso de todos os checks de PR.

O workflow CI valida PRs e pushes em `develop`. Em `main`, Release é o único
workflow responsável pelos checks pós-merge no SHA exato: se for o commit do
draft, os checks da release já cobrem esse push; caso contrário, executa os
checks do push mesmo sem draft. A retomada manual de release não perde os
checks nem os instaladores obrigatórios.

O fallback de CI dos PRs do bot compartilha concorrência por PR e identifica
head e base completos. Métricas comparativas são executadas para mudança de
código, dependências, assets ou harness; apenas mudanças de CI/Nix/docs ou
versões locais isoladas omitidas pelo classificador não exigem benchmarks.
Alterações desconhecidas executam o benchmark.

Antes de compilar, o CI valida a automação e a formatação. Os benchmarks e os
instaladores automáticos aguardam os testes do desktop. O build Nix usa o
AppImage publicado e roda quando mudam o flake, o pacote, o verificador ou a
automação, além de promoções, releases e validações sem diff disponível.
Uma alteração restrita ao pin Nix dispensa a compilação Rust.

Em pushes na `develop`, o CI procura uma execução aprovada do PR integrado
com a mesma base, árvore Git e cobertura de desktop e Nix. Em edições de PR,
também confere a cobertura de benchmarks e instaladores. Na dúvida, executa
os checks aplicáveis. A política do PR continua obrigatória.

Somente o job de publicação envia instaladores à release após os testes.
Ele compara os SHA-256 locais com os da API antes de publicar o rascunho.

Depois da publicação, o workflow também abre um PR `hotfix/nix-v*` para `main`
com a versão e o SHA-256 do novo AppImage. O Nix só passa a instalar a nova
versão após o merge desse PR. O job `Nix package`, que integra o gate
`CI passed`, avalia o flake sem mudar o lockfile, constrói a derivação com
sandbox e testa o executável instalado: versão, Stockfish UCI, primeiro quadro
da janela e renderização de uma cena de puzzles. Usa Xvfb e Vulkan por software
do mesmo nixpkgs fixado em `flake.lock`. No PR do bot, esses testes cobrem
exatamente o AppImage que será instalado pelo Nix. O check anterior à
publicação ainda cobre o pin existente, não o futuro AppImage.
A cena de puzzles é um fixture; o teste não substitui a validação de GPU, áudio,
importação e persistência em uma instalação real de NixOS.

Para retomar uma release interrompida, execute o workflow Release manualmente
em `main`, informando uma tag existente. Tags avulsas e mudanças manuais de
versão não publicam uma release.

## Empacotamento local

Instale Rust estável, Node.js, Python 3.11+ e o empacotador fixado:

```sh
cargo install cargo-packager --version 0.11.8 --locked
python scripts/package.py
```

No Linux, instale compilador C/C++, pkg-config, bibliotecas de desenvolvimento
ALSA, udev, XKB, Wayland, EGL e Vulkan, Mesa Vulkan, patchelf, file,
squashfs-tools e libfuse2. Use um display ativo ou `xvfb-run` com Xauth.
Compile no Ubuntu 22.04 para manter compatibilidade com sua glibc e versões
posteriores. O teste extrai o AppImage, verifica as bibliotecas gráficas e o
Stockfish e inicia o aplicativo com Vulkan.

No Windows, execute o comando nativamente com Rust MSVC, Visual Studio Build
Tools, Windows SDK, Node e Python. O script verifica instalação silenciosa,
renderização inicial e handshake UCI do motor empacotado, depois desinstala a
cópia temporária. O aplicativo requer um driver DirectX 12 ou Vulkan.

Os pacotes ficam em `target/packages/` e incluem Stockfish 19, licença GPL e
avisos de terceiros. O workflow `Rune installers` permite verificar os dois
alvos sem publicar uma release. Previews são automáticos em promoções de
`develop` para `main` e mudanças de dependências, de assets e de empacotamento;
para outras mudanças, adicione o rótulo `test-installers` ao PR ou dispare
manualmente. Um preview novo cancela o anterior do mesmo PR; releases e
execuções manuais permanecem independentes.
