use std::path::PathBuf;

pub type Result<T, E = Error> = std::result::Result<T, E>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("error de base de datos: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("datos internos no válidos: {0}")]
    Profile(#[from] opotester_core::ProfileError),
    #[error("temario interno no válido: {0}")]
    Syllabus(#[from] opotester_core::SyllabusError),
    #[error("correspondencias internas no válidas: {0}")]
    Mapping(String),
    #[error("JSON no válido en la base de datos: {0}")]
    Json(#[from] serde_json::Error),
    #[error("no se puede preparar la carpeta de datos {0}: {1}")]
    Io(PathBuf, std::io::Error),
    #[error("la pregunta {question} de {origin} usa el tema {topic} del temario «{syllabus}», que no existe")]
    UnknownTopic { syllabus: String, topic: u32, question: u32, origin: String },
    #[error(
        "la base de datos es de una versión más nueva de la aplicación (esquema {found}, esta versión entiende hasta {supported})"
    )]
    DbTooNew { found: u32, supported: u32 },
    #[error("{0}")]
    Invalid(String),
    #[error("el hilo de la base de datos se ha detenido")]
    Closed,
}
