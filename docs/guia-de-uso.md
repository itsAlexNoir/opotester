<!-- app:omit -->
<p align="center"><img src="../assets/logo/wordmark-light.png" alt="OpoTester" width="420"></p>
<!-- /app -->

# Guía de uso de OpoTester

OpoTester es una aplicación para preparar oposiciones tipo test, en el ordenador (macOS y Windows) y en el
móvil (Android): haces simulacros con la puntuación real del examen, repasas lo que fallas cuando toca, ves tu
progreso y mantienes tu propio banco de preguntas. Todo funciona sin conexión y tus datos se quedan en tu
dispositivo.

<!-- app:omit -->
**Índice**

1. [Instalar y abrir](#1-instalar-y-abrir)
2. [Primeros pasos en cinco minutos](#2-primeros-pasos-en-cinco-minutos)
3. [Cargar preguntas nuevas](#3-cargar-preguntas-nuevas)
4. [Empezar un examen](#4-empezar-un-examen)
5. [Durante el test](#5-durante-el-test)
6. [El resultado](#6-el-resultado)
7. [Las secciones de la aplicación](#7-las-secciones-de-la-aplicación)
8. [Cómo se calcula la nota](#8-cómo-se-calcula-la-nota)
9. [Copias de seguridad](#9-copias-de-seguridad)
10. [Problemas frecuentes](#10-problemas-frecuentes)

---
<!-- /app -->

<!-- app:omit -->
## 1. Instalar y abrir

1. Abre `Opotester_0.1.0_aarch64.dmg` y arrastra **Opotester** a **Aplicaciones**.
2. La primera vez, haz **clic derecho sobre la aplicación → Abrir → Abrir**. macOS lo pide porque la
   aplicación no está firmada con una cuenta de desarrollador de Apple; solo hace falta esa primera vez.

**Windows 11:** ejecuta el instalador `OpoTester_…_x64-setup.exe` (se instala solo para tu usuario, sin pedir
permisos de administrador). Si SmartScreen avisa de que no conoce al editor, pulsa *Más información → Ejecutar
de todas formas*; la aplicación no está firmada.

**Android (móvil):** copia el `.apk` al teléfono, ábrelo y permite «instalar apps de esta fuente» cuando Android
lo pida. Por dentro es la misma aplicación: abajo tienes la barra *Inicio · Nuevo · Repaso · Progreso · Más*
(en *Más* están Banco, Importar y el cambio de examen). En un test, el botón **Mapa** abre la lista de
preguntas, el botón *Atrás* de Android vuelve a la pantalla anterior y la pantalla no se apaga mientras
contestas. Para importar, pulsa **Elegir archivos…** y selecciona uno o varios `.md` (o el PDF del examen).
<!-- /app -->

<!-- app:inapp -->
## 1. Tus datos y el selector de examen
<!-- /app -->

<!-- app:mobile -->
En el móvil tienes abajo la barra *Inicio · Nuevo · Repaso · Progreso · Más* (en *Más* están Banco, Importar y el
cambio de examen). En un test, el botón **Mapa** abre la lista de preguntas, el botón *Atrás* de Android vuelve a
la pantalla anterior y la pantalla no se apaga mientras contestas.
<!-- /app -->

Tus datos (preguntas, tests hechos, repaso) están en un único archivo:
`~/Library/Application Support/OpoTester/opotester.db` (macOS), `%LOCALAPPDATA%\OpoTester\opotester.db`
(Windows) o dentro de la propia app (Android; ahí la única vía de sacarlos es la copia completa). Si quieres llevarte todo a otro ordenador, mira
[Copias de seguridad](#9-copias-de-seguridad).

Arriba a la izquierda, el selector **Examen** elige para qué oposición estudias (por ejemplo, *Tecnólogos
OPI · D3* o *TSE OPI · D3*). Cambia las reglas de puntuación, el temario y lo que ves en *Progreso* y *Banco*.
Los simulacros y el banco se recuerdan entre sesiones.

## 2. Primeros pasos en cinco minutos

1. **Importar** (menú de la izquierda; en el móvil, pestaña *Más*) → pulsa **Elegir carpeta…** (en el móvil,
   **Elegir archivos…** y marca todos los que quieras) y elige la carpeta con tus archivos de
   preguntas (`01_tema_preguntas.md`, `02_…`). Pulsa **Analizar**, revisa el resumen y pulsa **Importar**.
2. **Nuevo test** → **Simulacro oficial** → **Empezar test**.
3. Contesta. Cuando termines, **Finalizar → Finalizar y ver la nota**.
4. En el resultado, **Repasar fallos y blancos** te prepara un test con lo que has fallado.

A partir de ahí, **Inicio** te lleva de un vistazo a lo siguiente: seguir un test sin terminar, hacer un
simulacro o el repaso semanal.

---

## 3. Cargar preguntas nuevas

Hay tres formas de meter preguntas. La primera es la habitual; la segunda sirve para los exámenes reales de
convocatorias anteriores; la tercera, para mover tu banco entre ordenadores.

### 3.1 Tus propios archivos de preguntas (Markdown)

**Dónde:** menú **Importar**, pestaña **Preguntas (Markdown)**.

**Pasos**

1. Pulsa **Elegir carpeta…** (o **Elegir archivo…** para uno solo). También puedes escribir la ruta. En el
   móvil, pulsa **Elegir archivos…** y marca uno o varios.
2. Elige a qué **temario** corresponden los números de tema de los nombres de archivo.
3. Pulsa **Analizar**. Antes de escribir nada verás, archivo por archivo, cuántas preguntas se han leído, los
   **avisos** (cosas menores, como una alternativa sin espacio) y los **errores** (preguntas que no se pueden
   leer). Pulsa un archivo para ver sus preguntas con la clave marcada.
4. Si todo está bien, pulsa **Importar N preguntas**. Si hay errores, corrige el archivo y vuelve a
   analizar, o marca la casilla para importar solo las preguntas válidas.

**Cómo debe llamarse el archivo.** `NN_nombre_preguntas.md`, donde `NN` es el **número de tema** del temario
(`07_incertidumbre_preguntas.md` son preguntas del tema 7). Con ese número cada pregunta queda asignada a su
tema y su bloque. Los archivos que no terminan en `_preguntas.md` se ignoran al elegir una carpeta.

**Formato A: respuestas agrupadas** (el que usa tu banco actual)

```markdown
# Tema 7 · Incertidumbre y errores en el análisis de datos

**1.** Según el GUM, la incertidumbre típica es:

a) Una diferencia
b) Una desviación típica
c) Un error
d) Un intervalo

**2.** ¿Qué valor toma $\sigma^2$ si $\sigma = 3$?

a) 3
b) 6
c) 9
d) 12

---

*Respuestas 1-2: 1-b (GUM §2.3.1, p. 3) · 2-c (porque $3^2 = 9$).*
```

- Cada pregunta empieza con `**N.**`, seguido del enunciado, y tiene cuatro alternativas `a)` a `d)`.
- Después de un grupo de preguntas, un párrafo `*Respuestas 1-2: 1-b … · 2-c …*` indica la correcta de cada
  una. Lo que pongas entre paréntesis tras la letra es la **explicación** que se mostrará al corregir.

**Formato B: la correcta marcada con ✅**

```markdown
### 1. ¿Qué exigen los principios de Budapest para el acceso abierto?

a) Un embargo.
b) Gratuidad y reutilización con límite de autoría. ✅
c) Un DOI.
d) Revisión por pares.

**Justificación.** Budapest exige gratuidad y reutilización.
```

- Cada pregunta empieza con `### N.`; la alternativa correcta termina en ` ✅`.
- El párrafo `**Justificación.**` es la explicación.

El formato se detecta solo, archivo por archivo. En ambos puedes usar **Markdown** (`*cursiva*`, `**negrita**`,
`` `código` ``) y **fórmulas** entre dólares (`$x^2$`, y `$$…$$` para una fórmula en su propia línea).

**Qué pasa si importas lo mismo dos veces.** Nada se duplica. Una pregunta se reconoce por su texto (enunciado y
alternativas):

- Si cambias la **clave** (la respuesta correcta), la explicación o la referencia, se **actualiza** la pregunta
  existente y conserva su historial.
- Si cambias el **enunciado o las alternativas**, cuenta como una pregunta nueva.
- Los **temas** que hayas cambiado a mano en el Banco no se pierden al reimportar.

### 3.2 Un examen oficial en PDF

**Dónde:** menú **Importar**, pestaña **Examen oficial (PDF)**. La lectura de PDF viene incluida en la
aplicación; no hay que instalar nada.

**Pasos**

1. Elige la **carpeta del examen** (en el móvil, marca a la vez el PDF del cuestionario y el de la plantilla; con el PDF del cuestionario y el de la plantilla de respuestas; se busca
   en la carpeta y hasta dos niveles de subcarpetas) o el PDF del cuestionario. Si la plantilla está en otro sitio, indícala
   aparte. Si hay una plantilla provisional y otra definitiva, la definitiva corrige a la provisional.
2. Elige las **reglas de puntuación** del examen (por ejemplo, *Tecnólogos OPI · D3 2023*, con penalización
   1/4, o la convocatoria 2025, con 1/3), el **año** y un **nombre**.
3. Pulsa **Analizar**. Verás cuántas preguntas se han leído, cuántas son de **reserva**, cuáles **anuladas** y
   por cuál se sustituye cada una (por ejemplo, `10 → 101`).
4. Revisa la tabla. Para cada pregunta puedes **corregir la clave** (A–D, o **Anulada**) y cambiar el **tema**.
   El tema viene propuesto por parecido con tus otras preguntas ya clasificadas; si dudas, mira las
   alternativas que se sugieren en gris. Una pregunta sin clave en la plantilla se marca en rojo y no se
   puede importar hasta que elijas su respuesta.
5. Pulsa **Importar el examen**. Después aparece en **Nuevo test → Exámenes oficiales**, y sus preguntas se
   pueden usar en tests a medida (ver [Tests con preguntas oficiales](#tests-con-preguntas-oficiales)).

Las preguntas anuladas se guardan, pero **nunca salen en tests de práctica** y no puntúan en el examen. Los
PDF pierden las fórmulas, así que los enunciados oficiales se importan como texto plano.

### 3.3 Tu banco en JSON (copia o cambio de ordenador)

En **Banco → Copia de seguridad y exportación**: **Exportar banco (JSON)** guarda todas las preguntas con sus
claves, explicaciones y temas; **Importar banco (JSON)…** las carga en otra instalación. Para copiar todo
(también tus tests y tu repaso), usa la [copia completa](#9-copias-de-seguridad).

<!-- app:desktop -->
### 3.4 Desde la terminal (opcional)

```sh
opotester-cli validate  ruta/a/carpeta          # comprobar sin escribir nada
opotester-cli import    ruta/a/carpeta          # importar
opotester-cli import-exam carpeta-examen --profile tecnologos-opi-d3 --year 2026
opotester-cli stats                             # preguntas por tema
opotester-cli test --official --count 40        # test solo con preguntas oficiales, en Markdown
opotester-cli test --exam tecnologos-opi-d3-2023 --topic 12 --start   # y guardarlo para hacerlo en la app
```

`test` escribe las preguntas con la plantilla al final (`--out archivo.md` para guardarlo). Con `--start` queda
además como test sin terminar, listo para hacerlo en la aplicación. `opotester-cli exams` da los identificadores
de los exámenes.
<!-- /app -->

---

## 4. Empezar un examen

Hay varias formas; todas acaban en la pantalla del test.

### Desde Inicio

Los botones **Simulacro oficial**, **Repaso semanal** y **Otro test…** son atajos. Si dejaste un test a medias,
Inicio te ofrece **seguirlo** o descartarlo.

### Desde Nuevo test

**Nuevo test** es el centro de mando. Arriba, si has importado exámenes oficiales, aparecen en
**Exámenes oficiales** con un botón **Hacer este examen**: las preguntas reales, en su orden, con su tiempo y su
puntuación. Las anuladas se sustituyen por las preguntas de reserva al calcular la nota.

Debajo eliges un **tipo de test**:

| Tipo | Para qué sirve |
| :-- | :-- |
| **Simulacro oficial** | Mismo número de preguntas, secciones, tiempo y puntuación que el examen real, con preguntas de tu banco. |
| **Repaso semanal** | 40 preguntas con explicación: primero fallos y pendientes de repaso, luego nuevas. |
| **Por bloque o tema** | Solo lo que elijas del temario (despliega los bloques y marca los temas). |
| **Solo falladas** | Las preguntas cuya última respuesta fue un error. |
| **Pendientes de repaso** | Las que toca ver otra vez según tu calendario de repaso. |
| **Preguntas oficiales** | Solo preguntas reales de exámenes anteriores, mezcladas. Aparece si has importado algún examen. |
| **Personalizado** | Tú decides cada ajuste. |

Después puedes cambiar los **ajustes**:

- **Modo.** *Examen*: no ves si aciertas hasta el final. *Práctica*: cada respuesta se corrige al momento y
  ves la explicación.
- **Preguntas.** Cuántas (en el simulacro oficial es fijo).
- **Reloj.** *Sin reloj*, *Cuenta atrás* (con los minutos que quieras) o *Cronómetro*. Con cuenta atrás en modo
  examen puedes activar **Entregar solo al acabarse el tiempo**.
- **Qué preguntas.** Todas, nunca vistas, falladas, marcadas como dudosas o pendientes de repaso.
- **Reparto.** *Uniforme* o *Más de lo que peor llevo*, que reparte más preguntas de los temas que peor
  contestas.
- **Origen de las preguntas** (si has importado exámenes). *Todo el banco* o *Solo exámenes oficiales*; con
  esta última marca los exámenes que quieras (ninguno marcado = todos). Se combina con los demás ajustes: por
  ejemplo, las falladas de los temas 10 a 15 que salieron en el examen de 2023. Las preguntas anuladas por el
  tribunal nunca entran.
- Casillas para **mezclar el orden** de las preguntas y de las alternativas.

Abajo verás cuántas preguntas hay disponibles con esos criterios. Si hay menos de las pedidas, te lo avisa:
en un simulacro oficial con pocas preguntas, la nota se expresa sobre la escala completa como si el examen
entero fuese igual de bien. Pulsa **Empezar test**.

### Tests con preguntas oficiales

Con al menos un examen oficial importado, hay tres maneras de practicar con sus preguntas:

1. **El examen tal cual.** En **Exámenes oficiales**, **Hacer este examen**: el cuestionario completo, en su
   orden, con su tiempo, su plantilla y sus reservas.
2. **Preguntas oficiales.** El tipo de test del mismo nombre: 30 preguntas reales de todos tus exámenes,
   mezcladas y con corrección al momento. Cambia el número, el modo o el reloj en los ajustes.
3. **Cualquier test, solo con preguntas oficiales.** En cualquier tipo de test, en **Origen de las
   preguntas**, elige *Solo exámenes oficiales* y marca los exámenes que quieras (ninguno marcado = todos).

El origen se combina con el resto de ajustes. Algunos ejemplos:

| Quiero… | Cómo |
| :-- | :-- |
| Repasar las oficiales que fallé | **Solo falladas** + *Solo exámenes oficiales* |
| Ver las de un tema concreto que salieron en 2023 | **Por bloque o tema**, marca el tema + *Solo exámenes oficiales*, marca 2023 |
| Un simulacro con preguntas reales de varios años | **Simulacro oficial** + *Solo exámenes oficiales* |
| Practicar las del examen de 2026 sin seguir su orden | **Preguntas oficiales**, marca 2026, número = el del examen |

Junto a cada examen verás cuántas de sus preguntas se pueden usar. Las **anuladas** por el tribunal nunca
entran; las de **reserva** sí, porque tienen respuesta válida. Si una pregunta salió en varios exámenes, cuenta
para todos ellos, pero solo aparece una vez en el test.

<!-- app:desktop -->
Desde la terminal, `opotester-cli test` hace lo mismo y escribe el test en Markdown con la plantilla al final,
para imprimirlo o hacerlo en papel (ver [Desde la terminal](#34-desde-la-terminal-opcional)).
<!-- /app -->

---

## 5. Durante el test

La pantalla es una **lista que se recorre con scroll**: todas las preguntas seguidas.

- **Barra superior:** nombre del test, cuántas llevas respondidas, el reloj, **?** (atajos), **Salir** y
  **Finalizar**.
- **Panel «Preguntas»** (derecha): un número por pregunta. Se colorea según su estado (respondida, marcada,
  en blanco) y al pulsarlo saltas a ella.
- **Alternativas:** pulsa una para responder. En modo examen puedes cambiar de respuesta o borrarla; en
  práctica se corrige al responder.
- **Marcar:** señala una pregunta como dudosa para volver a ella; el test lo recuerda y luego puedes hacer
  tests solo con las marcadas.
- **Descartar** una alternativa (la tachas con el atajo `X` y su número) te ayuda a decidir si merece la pena
  arriesgar.
- **Pausa** (en práctica): detiene el reloj; al reanudar no pierdes tiempo.
- **Salir:** el test **se guarda solo** tras cada cambio. Si cierras la aplicación o sales, al volver a
  **Inicio** puedes seguir exactamente donde estabas, con el reloj correcto.

<!-- app:desktop -->
### Atajos de teclado

Pulsa **?** en el test para verlos.

| Tecla | Acción |
| :-- | :-- |
| `1`–`4` o `A`–`D` | Elegir alternativa |
| `J` o `↓` | Pregunta siguiente |
| `K` o `↑` | Pregunta anterior |
| `N` | Siguiente pregunta en blanco |
| `X` y luego el número | Descartar una alternativa |
| `F` | Marcar como dudosa |
| `⌫` | Borrar la respuesta (modo examen) |
| `?` | Mostrar la ayuda |
<!-- /app -->

### Terminar

Pulsa **Finalizar**. Antes de calcular la nota, la aplicación te dice cuántas preguntas has respondido, cuántas
dejas en blanco y cuántas marcaste como dudosas, y te recuerda que **un fallo resta 1/3** (según el examen): si
puedes descartar al menos una alternativa, suele compensar contestar. Puedes **Ir a la primera en blanco**,
**Seguir** o **Finalizar y ver la nota**. Con cuenta atrás y entrega automática, el test se entrega solo al
llegar a cero.

---

## 6. El resultado

- **Nota** sobre la escala del examen (por ejemplo, 0–20), **Aprobado / No aprobado** y el mínimo exigido.
  Verás también aciertos, fallos, blancos y la nota neta.
- Si algún parámetro del examen aún no está confirmado por el tribunal, aparece el aviso **«Parámetros por
  confirmar»** y la nota es orientativa.
- En exámenes oficiales, un aviso indica **cuántas preguntas anuló el tribunal** y por qué reservas se
  sustituyeron; en la revisión cada una lleva su etiqueta.
- **Por sección** (cuando el examen tiene varias) y **por bloque del temario**, con una barra de rendimiento.
- **Temas para repasar:** los temas donde más has fallado.
- **Repasar N fallos y blancos:** crea al momento un test solo con eso.
- **Revisión de preguntas:** todas, con tu respuesta y la correcta. Filtra por *Fallos*, *En blanco*,
  *Dudosas* o *Aciertos*. Cada pregunta puede mostrar su **explicación** y la referencia, y tiene
  **Reportar un problema** si la clave o el enunciado te parecen mal (el aviso queda en *Repaso*).

---

## 7. Las secciones de la aplicación

### Inicio
Resumen del examen elegido (número de preguntas, penalización, puntuación, tiempo), accesos rápidos para
empezar o seguir un test, el tamaño de tu banco y el **temario** con las preguntas que tienes por bloque y
por tema (los temas sin preguntas se señalan).

### Nuevo test
Todo lo descrito en [Empezar un examen](#4-empezar-un-examen).

### Repaso
Lo que fallas vuelve cuando toca, sin tener que acordarte.

- **Qué toca hoy:** pendientes de repaso, falladas, dudosas y preguntas vistas, con botones para
  **Repasar pendientes**, hacer el **Repaso semanal** o empezar tests de solo falladas o dudosas.
- **Cajas de repaso:** cada pregunta vive en una caja del 1 al 5. Un acierto la sube de caja y la aleja
  (reaparece a los **1, 3, 7, 14 y 30 días**). Un fallo la devuelve a la caja 1 para el día siguiente. Dejar en
  blanco no cambia nada. Una pregunta nueva que aciertas pasa directamente a la caja 2.
- **Problemas anotados:** los avisos que has dejado al corregir; puedes marcarlos como resueltos.
- **Historial:** todos tus tests, con enlace a cada resultado.

### Progreso
Para ver si vas bien de cara al examen (cuenta solo el examen elegido arriba a la izquierda).

- **Preparación:** temas practicados, temas «sólidos» (al menos 5 respuestas con un 70 % o más de aciertos) y
  acierto global.
- **Simulacros:** el porcentaje neto de cada simulacro terminado (aciertos menos la penalización, sobre las
  preguntas puntuables) en una gráfica con dos líneas: el **aprobado** (rojo) y el **objetivo de 65 %**
  (verde) que recomienda la guía de preparación. Solo cuentan los tests en modo examen.
- **Bloques a vigilar:** un bloque aparece aquí si has sacado menos del 50 % en él en cada uno de tus dos
  últimos simulacros (con al menos 3 preguntas suyas). Es la señal de que toca dedicarle un repaso.
- **Últimas 12 semanas por bloque:** mapa de calor de tu acierto por bloque y semana (más verde, mejor).
- **Cobertura del temario:** por cada tema, cuántas preguntas tienes, cuántas has respondido, tu acierto y
  cuándo lo viste por última vez.

### Banco
Tu colección de preguntas.

- **Buscar** por texto (encuentra palabras mientras escribes) y filtrar por **tema**, **origen** (tus archivos u
  oficiales por año) y **estado**: falladas, dudosas, nunca vistas, con problema abierto, sin tema o
  retiradas. Se muestran de 40 en 40.
- **Pulsa una pregunta** para abrir su editor: enunciado, alternativas (marca cuál es la correcta),
  explicación, referencia y temas. A la derecha ves la **vista previa** tal como se verá en el test, con
  Markdown y fórmulas. **Guardar cambios** los aplica; si la pregunta resultara idéntica a otra, te avisa.
- **Temas:** añade o quita con las etiquetas. Para muchas preguntas a la vez, marca sus casillas y usa la
  barra de acciones: **Añadir tema**, **Poner solo este tema**, **Retirar** o **Restaurar**.
- **Retirar de los tests:** la pregunta sigue en el banco pero deja de salir. **Borrar…** (con doble
  confirmación) solo se permite si ningún test la usó; si no, retírala.
- **Copia de seguridad y exportación:** banco y resultados en JSON/CSV y la copia completa
  ([más abajo](#9-copias-de-seguridad)).

### Importar
Las dos pestañas de [Cargar preguntas nuevas](#3-cargar-preguntas-nuevas).

### Vista previa de pregunta
Una pregunta de ejemplo con fórmulas, para comprobar cómo se ven, cómo se descartan alternativas y cuánto compensa arriesgar con la penalización del examen elegido. Para ver cómo quedará **tu** texto, abre la pregunta en **Banco**: el editor tiene su propia vista previa.

---

## 8. Cómo se calcula la nota

Cada examen define sus reglas (visibles en **Inicio → Reglas del examen**). La nota es:

```
nota = (aciertos − fallos × penalización) / preguntas puntuables × nota máxima
```

con la nota mínima en 0. Las preguntas en blanco ni suman ni restan. Por ejemplo, en el examen de Tecnólogos
de 2026 (100 preguntas, penalización 1/3, nota 0–20): 70 aciertos, 18 fallos y 12 en blanco dan
(70 − 18/3) / 100 × 20 = **12,8**.

Si un test tiene menos preguntas que el examen real, la nota se expresa sobre la misma escala (como si el
examen entero fuese igual de bien) y no se aplican los mínimos por sección. Las preguntas anuladas por el
tribunal no cuentan y las sustituye, en orden, la siguiente pregunta de reserva válida.

El tribunal puede subir la nota mínima de aprobado por encima de la que usa la aplicación; trátala como
orientativa.

---

## 9. Copias de seguridad

**Banco → Copia de seguridad y exportación → Copia completa.**

- **Guardar copia completa…** crea **un solo archivo** (`.db`) con todo: banco, exámenes oficiales, tests
  hechos, repaso y ajustes. Guárdalo de vez en cuando, por ejemplo en una carpeta sincronizada en la nube.
- **Restaurar una copia…** la carga en esta o en otra instalación. Antes de sustituir nada te muestra lo que
  contiene (preguntas, tests, exámenes) y te pide confirmación, y **guarda una copia de lo que tenías** en la
  carpeta `backups` junto a tu base de datos, para poder deshacerlo. Si el archivo no es una copia válida de
  OpoTester, no cambia nada.

Para pasar todo entre el ordenador y el móvil: **Guardar copia completa…** en uno (en Android eliges dónde, por
ejemplo *Descargas* o una carpeta de tu nube), pasa el archivo al otro dispositivo y **Restaurar una copia…**.

Para llevar solo las preguntas (sin tu historial), usa **Exportar banco (JSON)**. **Exportar resultados (CSV)**
saca tu historial de tests a una hoja de cálculo.

---

## 10. Problemas frecuentes

**«No hay archivos `*_preguntas.md` en esa carpeta».** Los archivos deben terminar en `_preguntas.md` y
empezar por el número de tema (`07_…`).

**Una pregunta sale con error en el análisis.** Abre el archivo en la línea indicada: lo habitual es una
pregunta sin cuatro alternativas, sin clave en el párrafo de respuestas o con dos alternativas marcadas ✅.

**«No encuentro el PDF del cuestionario».** Indica el PDF del cuestionario directamente en lugar de la
carpeta. Si el PDF es un escaneo (una imagen, sin texto que se pueda seleccionar), no se puede leer.

**Un PDF en la nube no se lee.** Si el archivo está solo «en línea» (no descargado), ábrelo o márcalo como
disponible sin conexión y vuelve a analizar.

**Con *Solo exámenes oficiales* no sale ninguna pregunta, o salen pocas.** Mira el número junto a cada examen.
Si filtras por temas, solo cuentan las preguntas oficiales que tienen tema asignado: al importar el examen se
proponen temas automáticamente, pero no para todas. Asígnalos en **Banco** (filtra por *sin tema*). Recuerda
también que las anuladas no se usan nunca.

**Al importar un examen aparecen avisos de sustituciones.** Significa que la lista de sustituciones del
tribunal no coincide con la que calcula la aplicación (la anulada y la reserva que la sustituye). Revisa la
tabla de claves y las preguntas anuladas.

<!-- app:omit -->
**No me deja abrir la aplicación.** Clic derecho → **Abrir** (ver [Instalar y abrir](#1-instalar-y-abrir)).
<!-- /app -->

<!-- app:desktop -->
**Quiero empezar de cero.** Con la aplicación cerrada, mueve `~/Library/Application Support/OpoTester/`
a otra carpeta: se creará una base de datos nueva al abrir. Si te arrepientes, devuélvela a su sitio.
<!-- /app -->

<!-- app:mobile -->
**Quiero empezar de cero.** Haz antes una **copia completa** si quieres poder volver. Después, en Android:
*Ajustes → Apps → OpoTester → Almacenamiento → Borrar datos*.
<!-- /app -->
