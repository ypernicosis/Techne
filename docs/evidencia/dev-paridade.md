# dev — paridade desta rodada

> três modos explícitos, com a gramática de cada referência e o motor que já
> existia. tudo abaixo foi usado na interface ou coberto por teste.

## 1. modos

| modo | referência | o que entrega |
| --- | --- | --- |
| **jogo** | Godot | abas `2d/3d/script/assetlib`, play/pause/stop, árvore de cena (`mundo`, câmera, player, chão, hud, luz, porta), viewport com seleção e fios, inspector (nome, transform, script, visibilidade, duplicar/apagar), painel de saída/depuração/animação e comando `cargo run` |
| **código** | Zed | árvore do projeto, abas + breadcrumbs, números de linha, highlight real para Rust/GDScript/JSON/TOML/Markdown, gutter de modificação, paleta de comandos, busca, salvar e rodar; o script do nó abre aqui e salvar recarrega a cena |
| **placa** | KiCad | abas `esquema/placa/biblioteca`, rail, camadas F.Cu/B.Cu/F.Silks/Edge.Cuts com cores e olho, ratsnest, referências, grade, zoom, DRC com erros/avisos e exportação KiCad/Gerber/SVG |

## 2. integração jogo ↔ código

- cada nó com script tem **abrir script** no inspector;
- o modo código abre o arquivo do nó e mostra o caminho no breadcrumb;
- salvar no editor marca o buffer e o jogo relê a cena ao voltar;
- o comando do projeto roda no painel de saída, com stdout/stderr reais.

## 3. testes

`cargo test -p techne --features screenshot studios::dev` → **15 passed**:
árvore de cena (criar/remover/duplicar), inspector, script do nó, buffer
(salvar/recarregar), modos, comando e saída, camadas/DRC, exportação.

Screenshots: `docs/evidencia/dev-jogo.png`, `dev-codigo.png`, `dev-placa.png`.

## 4. lacunas honestas

| lacuna | estado |
| --- | --- |
| física/colisão no play | o play roda o comando do projeto; não há simulação embutida no motor |
| LSP, terminal integrado e multiplayer | não existem; o editor é próprio |
| assetlib/importação de assets | aba presente, sem marketplace |
| biblioteca de símbolos/pegadas do KiCad | o editor desenha o que existe no projeto; não importa a biblioteca oficial |
| SPICE | simulação DC própria; sem SPICE completo |
| depuração com breakpoints | painel de saída, sem debugger |

O que não existe aparece desabilitado ou documentado; não há botão que finge
funcionar.
