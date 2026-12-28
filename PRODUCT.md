# Product

<!-- impeccable:product-schema 1 -->

## Platform

web

## Name

Gerchis' Notes, nombre oficial desde el 2026-12-22, con el apóstrofo recto en los textos. En carpetas y archivos se escribe `GerchisNotes`. La CLI y el MCP usan la abreviatura `gnotes`.

## Users

Uso personal: una persona que trabaja en su ordenador Windows y necesita apuntar cosas con agilidad. Suele usar las notas diarias de Obsidian.

## Product Purpose

Ver y editar las notas y tareas de un día elegido en un calendario, con el día actual seleccionado por defecto, desde una ventana siempre a mano.

## Operating Context

Ventana de Tauri estrecha y vertical (u horizontal, a elección desde el menú contextual), siempre encima y protegida de capturas. La carpeta de notas puede compartirse con Obsidian.

## Capabilities and Constraints

- Una nota Markdown por día, en archivo `.md`, con vista en vivo.
- Lista de tareas del día independiente de la nota, en SQLite.
- Todo en local.
- Ligera: poco consumo de RAM. Desde la 0.4.0 se mide durante el desarrollo (ver «Memoria» en `docs/arquitectura.md`).

## Brand Commitments

Interfaz sobria y familiar. Se orienta a un alcance internacional: hoy está en español, y lo nuevo que vea el usuario fuera de la interfaz (carpetas, archivos y nombres de configuración) va en inglés. El nombre de la aplicación, Gerchis' Notes, no se traduce.
