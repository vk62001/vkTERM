//! El menú de la app en macOS.
//!
//! winit enlaza «Salir» (⌘Q) a `terminate:`: la app se cerraba al momento, sin preguntar
//! aunque hubiera programas en marcha ni guardar las pestañas, y el atajo nunca llegaba a
//! vkTERM porque el menú se lo queda antes. Ahora «Salir» avisa a la app, que pregunta si
//! hace falta y guarda antes de cerrar. («Salir» desde el Dock sigue cerrando al momento;
//! por eso la sesión también se guarda cada pocos segundos.)

use std::sync::atomic::{AtomicBool, Ordering};

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{ClassType, DeclaredClass, declare_class, msg_send_id, mutability, sel};
use objc2_app_kit::{NSApplication, NSMenuItem};
use objc2_foundation::MainThreadMarker;

/// El portapapeles tiene una imagen y ningún texto (⌘V en Claude Code o Codex la adjunta).
pub fn clipboard_only_image() -> bool {
    let types = unsafe { objc2_app_kit::NSPasteboard::generalPasteboard().types() };
    let Some(types) = types else { return false };
    let names: Vec<String> = types.iter().map(|t| t.to_string()).collect();
    let image = names.iter().any(|t| matches!(t.as_str(), "public.png" | "public.tiff" | "public.jpeg" | "public.heic"));
    let text = names.iter().any(|t| matches!(t.as_str(), "public.utf8-plain-text" | "NSStringPboardType" | "public.file-url"));
    image && !text
}

/// Se eligió «Salir» en el menú.
pub static QUIT_REQUESTED: AtomicBool = AtomicBool::new(false);

declare_class!(
    struct QuitTarget;

    // SAFETY: NSObject no tiene requisitos para heredar de él; sin estado ni `Drop`.
    unsafe impl ClassType for QuitTarget {
        type Super = NSObject;
        type Mutability = mutability::InteriorMutable;
        const NAME: &'static str = "VKTermQuitTarget";
    }

    impl DeclaredClass for QuitTarget {}

    unsafe impl QuitTarget {
        #[method(vktermQuit:)]
        fn vkterm_quit(&self, _sender: Option<&AnyObject>) {
            QUIT_REQUESTED.store(true, Ordering::SeqCst);
            crate::wake();
        }
    }
);

fn quit_item(mtm: MainThreadMarker) -> Option<Retained<NSMenuItem>> {
    let app = NSApplication::sharedApplication(mtm);
    let menu = unsafe { app.mainMenu() }?;
    for top in unsafe { menu.itemArray() }.iter() {
        let Some(sub) = (unsafe { top.submenu() }) else { continue };
        for item in unsafe { sub.itemArray() }.iter_retained() {
            let action = unsafe { item.action() };
            if action == Some(sel!(terminate:)) || action == Some(sel!(vktermQuit:)) {
                return Some(item);
            }
        }
    }
    None
}

/// Hace que «Salir» pase por la app. Devuelve si encontró el menú (winit lo crea al
/// terminar de arrancar).
pub fn quit_through_app() -> bool {
    let Some(mtm) = MainThreadMarker::new() else { return false };
    let Some(item) = quit_item(mtm) else { return false };
    let target: Retained<QuitTarget> = unsafe { msg_send_id![super(QuitTarget::alloc().set_ivars(())), init] };
    let any: &AnyObject = &target;
    unsafe {
        item.setTarget(Some(any));
        item.setAction(Some(sel!(vktermQuit:)));
    }
    // El menú no retiene su destino: este vive lo que la app.
    std::mem::forget(target);
    true
}

/// Elige «Salir» en el menú, como el ratón o ⌘Q (pruebas con guion).
pub fn choose_quit() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let Some(item) = quit_item(mtm) else { return };
    let Some(menu) = (unsafe { item.menu() }) else { return };
    let i = unsafe { menu.indexOfItem(&item) };
    unsafe { menu.performActionForItemAtIndex(i) };
}
