#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum SourceSelection {
    #[default]
    Canonical,
    Specific(String),
}

impl SourceSelection {
    pub fn label(&self) -> String {
        match self {
            Self::Canonical => "Canonical".to_owned(),
            Self::Specific(source) => format!("Specific: {source}"),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum SourcePolicy {
    #[default]
    Canonical,
    IssuerPreferred,
    MarketDataPreferred,
    ManualPreferred,
    Specific(String),
}

impl SourcePolicy {
    pub const PRESETS: [Self; 4] = [
        Self::Canonical,
        Self::IssuerPreferred,
        Self::MarketDataPreferred,
        Self::ManualPreferred,
    ];

    pub fn label(&self) -> String {
        match self {
            Self::Canonical => "Canonical".to_owned(),
            Self::IssuerPreferred => "Issuer preferred".to_owned(),
            Self::MarketDataPreferred => "Market data preferred".to_owned(),
            Self::ManualPreferred => "Manual preferred".to_owned(),
            Self::Specific(source) => format!("Specific: {source}"),
        }
    }

    pub fn encode(&self) -> String {
        match self {
            Self::Canonical => "canonical".to_owned(),
            Self::IssuerPreferred => "issuer".to_owned(),
            Self::MarketDataPreferred => "market".to_owned(),
            Self::ManualPreferred => "manual".to_owned(),
            Self::Specific(source) => format!("specific:{source}"),
        }
    }

    pub fn decode(value: &str) -> Option<Self> {
        match value.trim() {
            "canonical" => Some(Self::Canonical),
            "issuer" => Some(Self::IssuerPreferred),
            "market" => Some(Self::MarketDataPreferred),
            "manual" => Some(Self::ManualPreferred),
            value => value
                .strip_prefix("specific:")
                .filter(|source| !source.is_empty())
                .map(|source| Self::Specific(source.to_owned())),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SourceResolutionStatus {
    Selected,
    Fallback,
    Missing,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceAvailability {
    pub available_sources: Vec<String>,
    pub requested_source: SourceSelection,
    pub effective_source: Option<String>,
    pub fallback_source: Option<String>,
    pub status: SourceResolutionStatus,
}

impl SourceAvailability {
    pub fn status_label(&self) -> &'static str {
        match self.status {
            SourceResolutionStatus::Selected => "SOURCE: selected",
            SourceResolutionStatus::Fallback => "SOURCE: fallback",
            SourceResolutionStatus::Missing => "SOURCE: missing",
        }
    }
}

pub fn resolve_source_selection(
    available_sources: &[String],
    requested_source: &SourceSelection,
    canonical_source: Option<&str>,
) -> SourceAvailability {
    let mut available = available_sources.to_vec();
    available.sort();
    available.dedup();

    let canonical = canonical_source
        .filter(|source| available.iter().any(|candidate| candidate == *source))
        .map(str::to_owned)
        .or_else(|| available.first().cloned());

    match requested_source {
        SourceSelection::Canonical => {
            let status = if canonical.is_some() {
                SourceResolutionStatus::Selected
            } else {
                SourceResolutionStatus::Missing
            };
            SourceAvailability {
                available_sources: available,
                requested_source: requested_source.clone(),
                effective_source: canonical,
                fallback_source: None,
                status,
            }
        }
        SourceSelection::Specific(source) => {
            if available.iter().any(|candidate| candidate == source) {
                SourceAvailability {
                    available_sources: available,
                    requested_source: requested_source.clone(),
                    effective_source: Some(source.clone()),
                    fallback_source: None,
                    status: SourceResolutionStatus::Selected,
                }
            } else {
                SourceAvailability {
                    available_sources: available,
                    requested_source: requested_source.clone(),
                    effective_source: canonical.clone(),
                    fallback_source: canonical,
                    status: SourceResolutionStatus::Fallback,
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uses_specific_source_when_available() {
        let available = vec!["seed".to_owned(), "stooq".to_owned()];
        let resolved = resolve_source_selection(
            &available,
            &SourceSelection::Specific("stooq".to_owned()),
            Some("seed"),
        );

        assert_eq!(resolved.effective_source.as_deref(), Some("stooq"));
        assert_eq!(resolved.status, SourceResolutionStatus::Selected);
    }

    #[test]
    fn falls_back_to_canonical_when_specific_source_is_missing() {
        let available = vec!["seed".to_owned(), "stooq".to_owned()];
        let resolved = resolve_source_selection(
            &available,
            &SourceSelection::Specific("yahoo".to_owned()),
            Some("seed"),
        );

        assert_eq!(resolved.effective_source.as_deref(), Some("seed"));
        assert_eq!(resolved.fallback_source.as_deref(), Some("seed"));
        assert_eq!(resolved.status, SourceResolutionStatus::Fallback);
    }

    #[test]
    fn source_policy_round_trips_specific_values() {
        let policy = SourcePolicy::Specific("issuer".to_owned());

        assert_eq!(SourcePolicy::decode(&policy.encode()), Some(policy));
    }
}
