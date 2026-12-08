# techne

<p align="center"><img src="brand/lockup.svg" width="460" alt="techne"></p>

**a engine do ateliet.**

O ateliet organiza o que foi arquitetado: as notas, as imagens, os storyboards, as páginas. O techne é onde isso é executado — as ferramentas, os testes, as peças que fazem o desenho funcionar.

*Techne* é o ofício. Vem do grego τέχνη, o saber fazer, e é a raiz de técnica e de tecnologia. O ateliet é o lugar; o techne é o que se sabe fazer nele.

## a marca

O símbolo é o painel redondo do ateliet, fechado em tinta e cortado por duas medianizes a 13°. No ateliê esse painel ainda estava em azul não-fotográfico — a parte do desenho que não foi passada a limpo. Aqui ele está inteiro, e o azul ficou no miolo: o eixo em volta do qual a peça gira.

A palavra é Newsreader Italic, a mesma do ateliet, em corpo de display. O logotipo sai em contornos, então nenhuma fonte vai junto.

![a construção da marca](brand/spec.svg)

## a paleta

| cor | valor | uso |
| --- | --- | --- |
| papel | `#F4F2EC` | fundo |
| nanquim | `#18181C` | a peça e a palavra |
| azul não-fotográfico | `#9BD3EA` | o miolo, uma vez por peça |
| guia | `#86C6E3` | fios de 1 px e medidas |

## arquivos

| arquivo | uso |
| --- | --- |
| `brand/mark.svg` | o símbolo sozinho, sobre fundos claros |
| `brand/mark-mono.svg` | uma cor (`currentColor`), para carimbo e favicon |
| `brand/wordmark.svg` | o logotipo em display (opsz 72) |
| `brand/wordmark-text.svg` | o logotipo em corpo de texto (opsz 16), abaixo de 24 px |
| `brand/lockup.svg` · `brand/lockup-dark.svg` | símbolo + palavra |
| `brand/icon.svg` · `brand/icon-small.svg` | ícone do app, 128 px para cima e 16 a 64 px |
| `brand/spec.svg` | a folha de construção |
| `brand/build.py` | a geometria; escreve todos os SVG |
| `preview/index.html` | a identidade em uma página |

## gerar

```sh
pip install fonttools uharfbuzz skia-pathops
python3 brand/build.py
```

O disco, as medianizes, o miolo e o logotipo saem todos da geometria em `build.py`; nada foi traçado à mão. Newsreader é da Production Type, SIL OFL 1.1. As fontes são baixadas para `~/.cache/techne-brand` e não entram no repositório.
