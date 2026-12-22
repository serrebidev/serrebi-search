//! The few GTK calls wxWidgets has no name for.

use std::ffi::{CStr, c_char, c_int, c_void};
use std::ptr::null_mut;

use gio::glib::translate::from_glib_full;
use wxdragon::prelude::*;

type Object = *mut c_void;

#[link(name = "gtk-3")]
#[link(name = "gdk-3")]
#[link(name = "atk-1.0")]
unsafe extern "C" {
	fn gtk_bin_get_child(bin: Object) -> Object;
	fn gtk_widget_get_accessible(widget: Object) -> Object;
	fn gtk_label_set_mnemonic_widget(label: Object, widget: Object);
	fn atk_object_set_name(object: Object, name: *const c_char);
	fn gtk_tree_path_new_from_indices(first: c_int, ...) -> Object;
	fn gtk_tree_path_free(path: Object);
	fn gtk_tree_view_set_cursor(tree: Object, path: Object, column: Object, start_editing: c_int);
	fn gdk_display_get_default() -> Object;
	fn gdk_display_get_app_launch_context(display: Object) -> Object;
}

/// The list itself, inside the scrolled window wx makes around it.
fn tree(list: &impl WxWidget) -> Object {
	unsafe { gtk_bin_get_child(list.get_handle()) }
}

/// Names the list for a screen reader and makes the label's Alt key go to it. wx ties the label
/// to the scrolled window instead, where the arrow keys do nothing.
pub fn name_list(list: &impl WxWidget, label: &StaticText, name: &CStr) {
	unsafe {
		atk_object_set_name(gtk_widget_get_accessible(tree(list)), name.as_ptr());
		gtk_label_set_mnemonic_widget(label.get_handle(), tree(list));
	}
}

/// Selects a row and puts the keyboard cursor on it. wx moves only the selection, so the
/// arrow keys would start from somewhere else.
pub fn go_to_row(list: &impl WxWidget, row: usize) {
	unsafe {
		let path = gtk_tree_path_new_from_indices(row as c_int, -1 as c_int);
		gtk_tree_view_set_cursor(tree(list), path, null_mut(), 0);
		gtk_tree_path_free(path);
	}
}

/// Lets the browser take the keyboard: without it the window manager may keep it here.
pub fn launch_context() -> gio::AppLaunchContext {
	unsafe {
		let context = gdk_display_get_app_launch_context(gdk_display_get_default());
		from_glib_full(context.cast::<gio::ffi::GAppLaunchContext>())
	}
}
