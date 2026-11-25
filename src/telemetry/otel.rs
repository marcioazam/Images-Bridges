//! Optional OTLP/HTTP trace export (D3). Compiled only with the `otel` feature.

use opentelemetry::{trace::TracerProvider as _, KeyValue};
use opentelemetry_otlp::{Protocol, SpanExporter, WithExportConfig};
use opentelemetry_sdk::{
    runtime::Tokio,
    trace::{span_processor_with_async_runtime::BatchSpanProcessor, SdkTracerProvider},
    Resource,
};
use tracing_subscriber::{registry::LookupSpan, Layer};

/// Builds the provider and the tracing layer. The endpoint comes from the
/// standard `OTEL_EXPORTER_OTLP_*` variables read by the exporter itself.
/// Must run inside the tokio runtime (the batch processor spawns on it).
pub fn layer<S>() -> Result<(SdkTracerProvider, impl Layer<S>), String>
where
    S: tracing::Subscriber + for<'a> LookupSpan<'a>,
{
    let exporter = SpanExporter::builder()
        .with_http()
        .with_protocol(Protocol::HttpBinary)
        .build()
        .map_err(|error| format!("otlp exporter: {error}"))?;
    let resource = Resource::builder()
        .with_service_name("azam-images-bridge")
        .with_attribute(KeyValue::new("service.version", env!("CARGO_PKG_VERSION")))
        .build();
    let provider = SdkTracerProvider::builder()
        .with_resource(resource)
        .with_span_processor(BatchSpanProcessor::builder(exporter, Tokio).build())
        .build();
    let tracer = provider.tracer("azam-images-bridge");
    Ok((provider, tracing_opentelemetry::layer().with_tracer(tracer)))
}
