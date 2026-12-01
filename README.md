# Metrônomo

Metrônomo para estudo de guitarra, contrabaixo e violão, nativo para Windows, escrito em Rust
(egui + cpal/WASAPI). Sem web view.

## Funcionalidades

- **Metrônomo:** 20–400 BPM, tap tempo, nomes de andamento, compassos simples e compostos
  com agrupamento (ex.: 7/8 = 2+2+3); nos compostos (6/8, 9/8, 12/8…) o pulso pode ser a
  figura (♪ = 180) ou a figura pontuada (♩. = 60, 2 tempos de 3 colcheias), e trocar o
  pulso converte o BPM sem mudar o andamento (também ao mudar o numerador na mesma figura,
  7/8 ↔ 9/8; com o treinador tocando, a linha do pulso fica desabilitada); acento por tempo (Acento,
  Normal, Fraco, Mudo),
  subdivisões (semínima a septina, mais swing; no pulso pontuado 1, 3 ou 6 por tempo) com
  máscara e swing de 50 a 75 %,
  7 timbres sintetizados + contagem falada (voz do Windows), mixer por camada,
  contagem inicial e indicador em blocos, pêndulo ou círculo.
- **Treinador de andamento:** degraus, rampa contínua ou sobe-e-desce; ação ao final
  (Manter, Parar, Recomeçar); compassos mudos (gap) e silêncio aleatório para
  testar o tempo interno; temporizador de exercício.
- **Polirritmia:** duas camadas (ex.: 3:2, 4:3), referência e anéis/grade sincronizados.
- **Setlists:** bibliotecas com presets, busca, reordenação, importação/exportação JSON,
  item anterior/próximo pelo teclado.
- **Prática:** registro automático das sessões (com o pulso de cada uma), sequência de
  dias, meta diária, minutos por dia, maior BPM e evolução por exercício (contados na unidade
  do exercício — colcheias, semínimas ou pulsos da referência —, para comparar pulsos) e
  exportação CSV.
- **Modo compacto** (Ctrl+M) com opção de fixar no topo, tema claro/escuro/sistema,
  compensação visual de latência e piscar da tela no tempo 1.

## Atalhos

| Ação | Tecla |
|---|---|
| Iniciar / parar | Espaço |
| Tap tempo | T |
| ±1 BPM / ±5 BPM | ↑ ↓ / Shift + ↑ ↓ |
| Numerador do compasso | 1 – 9 |
| Item anterior / próximo do setlist | PgUp / PgDn |
| Modo compacto | Ctrl + M |

Os atalhos ficam inativos enquanto um campo de texto tem foco, um diálogo está aberto ou uma
lista suspensa está aberta. Parado, o Espaço toca o modo do Play da tela (Compasso no
Metrônomo e no Treinador, que também descreve o programa no Compasso; Polirritmia na tela
dela; nas outras telas, o modo do preset). Tocando, o Espaço só para: com um modo tocando, o Play da tela do
outro modo troca de modo (“Tocar no modo Compasso”). Nas confirmações, o foco do teclado começa
em “Cancelar” (Tab vai a “Confirmar”).

## Compilar e executar

Requisitos: Windows 10/11 e Rust 1.99 ou mais novo (`rustup` com o alvo MSVC).

```powershell
cargo run --release
```

O executável fica em `target\release\metronomo.exe` e não precisa de instalação.

Verificações usadas no desenvolvimento:

```powershell
cargo test --workspace
```

```powershell
cargo clippy --workspace --all-targets -- -D warnings
```

## Dados

Presets, setlists, histórico e configurações ficam em `%APPDATA%\Metronomo` (JSON com versão).
Cada gravação é atômica e mantém uma cópia `.bak`; arquivos ilegíveis são guardados como
`.corrompido-AAAAMMDD-HHMMSS` (renomeados, ou copiados se estiverem em uso) e o app segue com o
`.bak` ou os padrões; se nem isso der certo, ficam protegidos. A cópia `.bak` ilegível também é
guardada (`….bak.corrompido-…`) antes de qualquer gravação. Um arquivo que não pode
ser aberto (em uso por outro programa) ou que foi gravado por uma versão mais nova fica protegido:
o app avisa numa faixa fixa e não o sobrescreve. O log fica em `metronomo.log` e falhas inesperadas
em `crash.log`, na mesma pasta.

## Arquitetura

Workspace em camadas, com dependências só para dentro:

| Crate | Papel |
|---|---|
| `domain` | Regras musicais e modelos (sem E/S) |
| `engine` | Agendador de áudio com precisão de amostra, sem alocação no callback |
| `application` | Casos de uso, `AppController` e portas (traits) |
| `infrastructure` | cpal/WASAPI, arquivos JSON, voz WinRT, diálogos, CSV |
| `ui` | Telas e widgets egui, tema próprio |
| `app` | Composição (injeção de dependências) e inicialização |

Detalhes em [docs/PLANO.md](docs/PLANO.md).
