# techne

<p align="center"><img src="brand/lockup.svg" width="460" alt="techne"></p>

<p align="center"><sub><a href="https://ypernicosis.github.io/Techne/">a identidade em uma página</a></sub></p>

**a engine do ateliet.**

O ateliet organiza o que foi arquitetado: as notas, as imagens, os storyboards, as páginas. O techne é onde isso é executado — as ferramentas, os testes, as peças que fazem o desenho funcionar.

*Techne* é o ofício. Vem do grego τέχνη, o saber fazer, e é a raiz de técnica e de tecnologia. O ateliet é o lugar; o techne é o que se sabe fazer nele.

## a marca

O símbolo é o painel redondo do ateliet, fechado em tinta e cortado por duas medianizes a 13°. No ateliê esse painel ainda estava em azul não-fotográfico — a parte do desenho que não foi passada a limpo. Aqui ele está inteiro, e o azul ficou no miolo: o eixo em volta do qual a peça gira.

![o símbolo](brand/plate-mark.svg)

## o logotipo

A palavra é Newsreader Italic, a mesma do ateliet, em corpo de display. O disco assenta na linha de base e tem 1,08 da altura das maiúsculas; o espaço até a letra é 0,36 do diâmetro. O logotipo sai em contornos, então nenhuma fonte vai junto.

![o logotipo](brand/plate-lockup.svg)

![o logotipo em fundo escuro](brand/plate-lockup-dark.svg)

## a paleta

Três cores, e a guia. O azul aparece uma vez por peça, sempre no miolo; a guia só em fio de 1 px.

![a paleta](brand/plate-palette.svg)

| cor | valor | uso |
| --- | --- | --- |
| papel | `#F4F2EC` | fundo |
| nanquim | `#18181C` | a peça e a palavra |
| azul não-fotográfico | `#9BD3EA` | o miolo, uma vez por peça |
| guia | `#86C6E3` | fios de 1 px e medidas |

## o ícone

Abaixo de 32 px de diâmetro, o `icon-small` entra no lugar do `icon`: a peça cresce e as medianizes engrossam para o desenho sobreviver ao tamanho.

![os ícones](brand/plate-icons.svg)

## a construção

![a folha de construção](brand/spec.svg)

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
| `brand/plate-*.svg` | as pranchas deste README |
| `brand/build.py` | a geometria; escreve todos os SVG |
| `index.html` | a identidade em uma página |

## gerar

```sh
pip install fonttools uharfbuzz skia-pathops
python3 brand/build.py
```

O disco, as medianizes, o miolo e o logotipo saem todos da geometria em `build.py`; nada foi traçado à mão. Newsreader é da Production Type, SIL OFL 1.1. As fontes são baixadas para `~/.cache/techne-brand` e não entram no repositório.
