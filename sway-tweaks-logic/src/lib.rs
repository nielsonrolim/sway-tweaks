//! A lógica do Sway Tweaks, sem GTK.
//!
//! A fronteira entre o leitor do config e o modelo dos ajustes:
//! - o `reader` devolve as diretivas na ordem em que o Sway as lê ([`reader::Directive`]). As palavras de
//!   uma diretiva vêm sem o comentário, com as variáveis `$` trocadas e separadas por espaço; uma palavra
//!   entre aspas fora de colchetes perde as aspas; um critério entre colchetes é uma palavra só, como está
//!   escrito, aspas e espaços dentro dele incluídos (`[app_id="Foo Bar"]`); `,` e `;` fora de aspas e
//!   colchetes são palavras próprias; o conteúdo de um bloco (`input type:touchpad { tap enabled }`) vem com
//!   as palavras do cabeçalho na frente (`input type:touchpad tap enabled`); cada arquivo incluído aparece
//!   como `include <caminho achado>`, no arquivo que o inclui;
//! - o `model` diz a que ajuste uma diretiva pertence ([`model::key_of`], e [`model::keys_of`] com o `input *`, que muda mais de um);
//! - o `reader::conflicts` junta os dois e acha o que é lido depois do nosso arquivo.

pub mod apply;
pub mod autotiling;
pub mod bar;
pub mod file;
pub mod input;
pub mod keyboard;
pub mod model;
pub mod opacity;
pub mod reader;
pub mod save;
pub mod session;
pub mod shortcuts;
