mod class_remap;
mod error;
mod hierarchy;
mod jar;
mod mixin;
mod remapping;
mod resolver;

pub use class_remap::{RemappedClass, StringValueHook, remap_class};
pub use error::RemapError;
pub use hierarchy::ClassHierarchy;
pub use mixin::{MixinHook, mixin_targets};
pub use jar::{ClassOutput, RemappedJar, hierarchy_of, remap_jar, strip_to_api};
pub use remapping::Remapping;
pub use resolver::MemberResolver;

#[derive(Debug, Clone)]
pub struct OutputMapping {
    pub remapping: std::sync::Arc<Remapping>,
    pub hierarchy: std::sync::Arc<ClassHierarchy>,
}
