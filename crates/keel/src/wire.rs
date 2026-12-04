use crate::adapt::Error;
use crate::ddl::Grain;
use std::future::Future;

#[derive(Clone, Debug, PartialEq)]
pub enum Scalar {
    Null,
    Int(i64),
    Text(String),
}

impl Scalar {
    pub fn int(&self) -> i64 {
        match self {
            Scalar::Int(value) => *value,
            _ => 0,
        }
    }

    pub fn opt(&self) -> Option<i64> {
        match self {
            Scalar::Int(value) => Some(*value),
            _ => None,
        }
    }

    pub fn text(&self) -> String {
        match self {
            Scalar::Text(value) => value.clone(),
            Scalar::Int(value) => value.to_string(),
            Scalar::Null => String::new(),
        }
    }
}

pub trait Wire: Send {
    fn grain(&self) -> Grain;
    fn run(
        &mut self,
        sql: &str,
        args: &[Scalar],
    ) -> impl Future<Output = Result<u64, Error>> + Send;
    fn plant(
        &mut self,
        sql: &str,
        args: &[Scalar],
    ) -> impl Future<Output = Result<i64, Error>> + Send;
    fn rows(
        &mut self,
        sql: &str,
        args: &[Scalar],
    ) -> impl Future<Output = Result<Vec<Vec<Scalar>>, Error>> + Send;
    fn script(&mut self, sql: &str) -> impl Future<Output = Result<(), Error>> + Send;
    fn revive(&mut self) -> impl Future<Output = Result<(), Error>> + Send {
        async { Ok(()) }
    }
    fn epoch(&mut self) -> impl Future<Output = Result<Option<String>, Error>> + Send {
        async { Ok(None) }
    }
}
