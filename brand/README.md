# marca

## conceito

*Techne* é a palavra grega para o ofício: o saber fazer, e não a coisa feita. É a raiz de técnica e de tecnologia. O ateliet é a oficina onde o trabalho é guardado e organizado; o techne é o que acontece quando esse trabalho sai do papel e vira execução.

O símbolo é o painel redondo do ateliet, o quadro que lá ainda estava em azul não-fotográfico — a parte do desenho que o desenhista não passou a limpo. Aqui ele está fechado em tinta e cortado por duas medianizes a 13°, o ângulo das hastes do itálico do logotipo. O miolo, onde as medianizes se cruzam, é o único azul: o eixo em volta do qual a peça gira. A página virou peça, o esboço virou plano, o azul ficou no centro.

As medianizes cortam o disco de fora a fora, como as da página do ateliet. No mangá esse espaço é o *ma* (間), a passagem do tempo entre um quadro e outro. Aqui ele é o espaço onde a peça respira.

## geometria

Tudo está em `build.py`. A caixa é a mesma do ateliet (232 a 792 de uma tela de 1024): as duas marcas compartilham a grade.

| medida | valor |
| --- | --- |
| caixa | 560 × 560 |
| disco | ø 560 |
| medianiz | 44, a mesma da página do ateliet |
| eixo | ø 44 |
| ângulo | 13°, o mesmo do itálico |

## elementos

| arquivo | uso |
| --- | --- |
| `icon.svg` | ícone do app (128 px para cima), com a pastilha de papel |
| `icon-small.svg` | ícone em tamanho óptico pequeno (16 a 64 px): peça maior, medianizes mais grossas |
| `mark.svg` | o símbolo sozinho |
| `mark-mono.svg` | uma cor (`currentColor`); para gravar, carimbar, favicon monocromático |
| `wordmark.svg` | o logotipo, Newsreader Italic em corpo de display (opsz 72), contornado |
| `wordmark-text.svg` | o mesmo logotipo em corpo de texto (opsz 16), abaixo de uns 24 px de altura |
| `lockup.svg` · `lockup-dark.svg` | símbolo + logotipo; no fundo escuro a peça e a palavra ficam em papel |
| `spec.svg` | a folha de construção, para apresentação e conferência |

## regras

- Tudo em minúsculas nos textos e nas peças: "techne", nunca "TECHNE".
- Três cores e nenhuma outra: papel `#F4F2EC`, nanquim `#18181C`, azul não-fotográfico `#9BD3EA`. A guia `#86C6E3` só em fio de 1 px.
- O azul é o eixo, e aparece uma vez por peça. Nunca em texto, nunca em área maior que o miolo.
- As medianizes são sempre papel. Em fundo escuro, a peça e a palavra vão em papel e o miolo continua azul.
- A marca não gira, não estica, não ganha sombra, contorno nem degradê. O 13° já está nela.
- No lockup o disco tem 1,08 da altura das maiúsculas e assenta na linha de base; o espaço é 0,36 do diâmetro. Não alinhar pela altura das ascendentes.
- Abaixo de 32 px de diâmetro, usar `icon-small.svg`: peça maior, medianizes mais grossas.

## gerar

```sh
pip install fonttools uharfbuzz skia-pathops
python3 brand/build.py
```

A geometria está toda no script. As fontes são baixadas do Google Fonts na primeira vez para `~/.cache/techne-brand` e não vão para o repositório; o logotipo sai em contornos. Newsreader é da Production Type, licença SIL OFL 1.1.
