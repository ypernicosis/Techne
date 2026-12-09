# Plugins — VST3 e Audio Unit (com o FL Studio no caminho)

O audio studio passou a ter uma cadeia de inserts por faixa. A engine
hospeda **VST3** (macOS, Windows e Linux) e **Audio Unit v2** (macOS),
que são os formatos usados pelos plugins modernos do FL Studio — e o
próprio FL Studio aparece como um plugin AU nesta máquina.

## O que o FL Studio é, e o que ele não é

- **FL Studio** em si está instalado em `/Library/Audio/Plug-Ins/Components/FL Studio.component`
  e é um **Audio Unit (instrumento)**. Ele aparece na varredura como
  `FL Studio · Image-Line · au · instrument`.
- **FL Studio VSTi** também existe em `/Library/Audio/Plug-Ins/VST/FL Studio VSTi.vst`,
  mas é VST2. VST2 é um SDK descontinuado e não é carregado por esta engine;
  no macOS, a versão AU cobre o mesmo aplicativo.
- Os **plugins nativos Fruity** (Fruity Limiter, Gross Beat, FLEX, Sytrus,
  Harmor, etc.) **não são VST/AU**. Eles são módulos internos do FL Studio
  e não têm uma ABI pública que outro host possa carregar. O navegador
  mostra quantos foram encontrados e explica isso; não finge que consegue
  abri-los. Para usá-los, abra o FL Studio (ou exporte os stems do FL e
  traga-os para a sessão).
- Plugins **VST3/AU de terceiros** (o que normalmente se instala no FL)
  são hospedados de verdade, com áudio, parâmetros, bypass, estado e
  render no mix/stems.
- Uma faixa pode ter um **instrumento** (AU/VST3i), inclusive o FL Studio
  AU, e receber **notas MIDI** importadas de um `.mid`. O render envia
  note-on/note-off sample-accurate para o instrumento e depois passa o
  resultado pelos inserts.

## Onde ficam

O `PluginRef` é serializado dentro de cada `Track` do `.taudio`:

```json
{
  "name": "AUDynamicsProcessor",
  "vendor": "Apple",
  "format": "au",
  "unique_id": "aufx:dcmp:appl",
  "path": "",
  "category": "effect",
  "bypass": false,
  "params": [{ "id": 0, "value": -12.0 }],
  "state": [ ... ]
}
```

- `params` são valores nativos do plugin (não normalizados 0..1).
- `state` é o blob opaco de `PluginCore::save_state`; serve para plugins
  com presets internos que não se reconstroem só pelos parâmetros.
- A cadeia é processada **antes** do fader/pan da faixa, como inserts de
  DAW. O fader/pan continua depois, e o master no fim.

## Como usar

1. Abra uma sessão e vá em **plugins**.
2. A varredura lista Audio Units e VST3 instalados; `filtrar` procura por
   nome/fabricante.
3. Para um efeito: selecione a faixa e clique **adicionar como insert**.
   Para um instrumento (FL Studio AU, DLSMusicDevice, um VST3i): clique
   **usar como instrumento** e depois **importar MIDI** no cartão do
   instrumento.
4. **parâmetros** abre os controles do plugin; **estado** captura o preset
   opaco para o `.taudio`; **bypass** desliga o insert sem removê-lo.
5. Tocar ou exportar refaz o mix com a cadeia e com as notas MIDI. Os stems
   saem processados.

## Varrer de novo

O catálogo fica em `.obsidian/techne/plugins.json` e é carregado na próxima
sessão. O botão de recarregar no cabeçalho da lista força uma nova varredura.
A varredura roda numa thread separada; carregar/ativar um plugin para ler
parâmetros também.

## Verificação

`core/examples/plugin_probe.rs`:

- varre as AU e VST3 do sistema;
- encontra o FL Studio como AU;
- pega um efeito real do sistema (`AUDynamicsProcessor`, `AULowPass`,
  `AUReverb2`…), ativa em 48 kHz/512 e processa um seno de 440 Hz;
- imprime RMS antes/depois, erros e alguns parâmetros.

```sh
cargo run -p techne_core --example plugin_probe
```

Saída nesta máquina (macOS, 8 dez. 2026):

```
AU: 37 · VST3: 0 · total: 37
FL Studio: 120 plugins Fruity nativos detectados (não são VST/AU)
  FL Studio plugin: FL Studio · Image-Line · au · instrument

processando com AUDelay (au, effect)
plugins processados: ["AUDelay"]
erros: []
RMS antes 0.14142 · depois 0.10000 · pico depois 0.14142
parâmetros: 4
  Dry/Wet Mix = 50.000
  Delay Time = 1.000
  Feedback = 50.000
  Lowpass Cutoff Frequency = 15000.000
```

Isso prova três coisas: a varredura encontra o FL Studio como AU, os plugins
nativos Fruity são reconhecidos (120) e um efeito AU real processou áudio de
verdade pela mesma `process_chain` que o render usa.

Um insert dentro de uma sessão (clip WAV de 2 s + `AUDelay`) também foi
medido; o mix seco e o mix com o insert são diferentes:

```
efeito: AUDelay · au · effect
dry: pico 0.20000 rms 0.14142 · wet: pico 0.28279 rms 0.15809
amostras diferentes: 191952 · maior delta: 0.082888 · plugins: 1 · erros: []
OK: o insert AU alterou o mix da sessão.
```

E uma faixa de instrumento com notas MIDI gerou áudio através de um AU
instrument (`AUMIDISynth`):

```
instrumento: AUMIDISynth · au · instrument
plugins processados: 1
erros: []
mix: 96000 frames · pico 0.32377 · RMS 0.16560
OK: as notas MIDI chegaram ao instrumento e geraram áudio.
```

Os três comandos são:

```sh
cargo run -p techne_core --example plugin_probe
cargo run -p techne_core --example session_plugin_probe
cargo run -p techne_core --example instrument_probe
```

A UI do estúdio (aba plugins, instrumento e arranjo) também typechecka com o
binário:

```sh
cargo check --bin techne --no-default-features --features audio
# Finished `dev` profile ... (exit 0)
```

O FL Studio AU também recebe as notas (`--fl`), mas com o projeto interno
vazio ele devolve silêncio; o teste mostra `pico 0.00000` e explica que o
projeto do FL precisa ter um gerador. O editor nativo do AU não está
embutido, então essa configuração é feita no próprio FL Studio.

## Limites

- Sem VST2 (o FL Studio VSTi é VST2; use o AU no macOS).
- Instrumentos recebem notas de um `.mid` importado, mas ainda não há piano
  roll para desenhar/editar notas na tela.
- O FL Studio AU é um instrumento: as notas vão para ele, mas ele só produz
  som se o projeto interno do FL tiver um instrumento/canal configurado.
- Sem editor nativo embutido: os parâmetros são editáveis na janela do
  techne; o GUI do plugin não é embutido.
- Sem isolamento de processo: um plugin que derruba o processo derruba o
  app (a varredura VST3 pode carregar código de terceiros).
- O processamento é offline, no render do mix; não há cadeia de tempo real
  por bloco com automação.
- Latência/tail dos plugins não é compensada; o retorno de reverb pode ser
  cortado no fim da sessão.
