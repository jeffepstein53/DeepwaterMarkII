//! The algorithms the trainer knows (public/ml/train.py), by family, with their parameters and the ranges the page
//! offers (port of src/ml/Catalog). Shared by the ML page and the "ml" skill (tools.rs), which checks every argument
//! against it. Labels and descriptions follow the interface language (context "ai").
use dw_core::i18n::tr;
use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Param {
    pub key: String,
    pub label: String,
    /// 'i' integer, 'd' decimal, 's' text, 'c' choice among options
    #[serde(rename = "type")]
    pub kind: char,
    /// 's' (hidden_layers): min, max of each number, 0 = unchecked
    pub min: f64,
    pub max: f64,
    pub def: f64,
    pub step: f64,
    /// default of 's' and 'c'
    pub text: String,
    /// 'c'
    pub options: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Algo {
    pub id: String,
    pub name: String,
    pub desc: String,
    pub params: Vec<Param>,
    /// Python module that must import ("lightgbm", "xgboost", "torch"), empty if none
    pub needs: String,
    /// 0 supervised, 1 unsupervised, 2 semi-supervised, 3 self-supervised, 4 reinforcement
    pub family: i32,
}

fn t(s: &str) -> String {
    tr("ai", s)
}
fn p(key: &str, label: &str, kind: char, min: f64, max: f64, def: f64, step: f64) -> Param {
    Param { key: key.into(), label: t(label), kind, min, max, def, step, text: String::new(), options: vec![] }
}
fn s(key: &str, label: &str, min: f64, max: f64, text: &str) -> Param {
    Param { key: key.into(), label: t(label), kind: 's', min, max, def: 0.0, step: 0.0, text: text.into(), options: vec![] }
}
fn c(key: &str, label: &str, text: &str, options: &[&str]) -> Param {
    Param { key: key.into(), label: t(label), kind: 'c', min: 0.0, max: 0.0, def: 0.0, step: 0.0, text: text.into(), options: options.iter().map(|x| x.to_string()).collect() }
}
fn al(id: &str, name: String, desc: &str, params: Vec<Param>, needs: &str, family: i32) -> Algo {
    Algo { id: id.into(), name, desc: t(desc), params, needs: needs.into(), family }
}

/// Built at each call: the labels follow the interface language.
pub fn algos() -> Vec<Algo> {
    let iterations = || p("n_estimators", "Iterations", 'i', 10.0, 5000.0, 300.0, 50.0);
    let lr = || p("learning_rate", "Learning rate", 'd', 0.001, 1.0, 0.05, 0.01);
    let depth = || p("max_depth", "Max depth (0 = none)", 'i', 0.0, 30.0, 0.0, 1.0);
    let share = || p("labelled_share", "Training rows that keep their label", 'd', 0.005, 1.0, 0.1, 0.05);
    let window = || p("window", "Window (rows)", 'i', 5.0, 120.0, 20.0, 1.0);
    let emb = || p("embedding", "Embedding size", 'i', 2.0, 128.0, 16.0, 1.0);
    let epochs = || p("epochs", "Epochs", 'i', 1.0, 500.0, 40.0, 5.0);
    let slr = || p("learning_rate", "Learning rate", 'd', 0.001, 0.1, 0.001, 0.001);
    let gamma = || p("gamma", "Patience (discount)", 'd', 0.0, 0.99, 0.9, 0.05);
    let cost = || p("cost_bp", "Costs (bp per position change)", 'd', 0.0, 100.0, 2.0, 0.5);
    let positions = || c("positions", "Positions", "long_short", &["long_short", "long_only"]);
    let contamination = || p("contamination", "Share flagged as unusual", 'd', 0.001, 0.5, 0.02, 0.005);
    vec![
        al("linear", t("Linear / logistic"), "Weighted sum of the features (logistic regression for classes, ridge for values). Fast, readable, a good first baseline.",
            vec![p("regularization", "Regularization", 'd', 0.001, 100.0, 1.0, 0.1)], "", 0),
        al("random_forest", t("Random forest"), "Hundreds of decision trees on random samples, averaged. Robust, little tuning, catches non-linear effects.",
            vec![p("n_estimators", "Trees", 'i', 10.0, 2000.0, 300.0, 50.0), p("max_depth", "Max depth (0 = none)", 'i', 0.0, 50.0, 0.0, 1.0),
                 p("min_samples_leaf", "Min rows per leaf", 'i', 1.0, 500.0, 5.0, 1.0)], "", 0),
        al("hist_gb", t("Gradient boosting"), "Trees added one by one, each correcting the previous ones (scikit-learn's histogram boosting). Often the most accurate on tables.",
            vec![iterations(), lr(), depth()], "", 0),
        al("lightgbm", "LightGBM".into(), "Microsoft's gradient boosting: fast on large tables.", vec![iterations(), lr(), depth()], "lightgbm", 0),
        al("xgboost", "XGBoost".into(), "The classic gradient boosting library.",
            vec![iterations(), lr(), p("max_depth", "Max depth (0 = 6)", 'i', 0.0, 30.0, 6.0, 1.0)], "xgboost", 0),
        al("knn", t("Nearest neighbours"), "Answers like the most similar past rows. Simple; needs features on comparable scales (done for you).",
            vec![p("n_neighbors", "Neighbours", 'i', 1.0, 500.0, 15.0, 1.0)], "", 0),
        al("svm", t("Support vector machine"), "Finds the widest boundary between classes (or a tube around values). Good on small tables, slow on big ones.",
            vec![p("c", "C (strictness)", 'd', 0.01, 1000.0, 1.0, 0.5)], "", 0),
        al("mlp", t("Neural network (MLP)"), "Layers of neurons trained by back-propagation, with early stopping on a held-out part of the training rows.",
            vec![s("hidden_layers", "Hidden layers", 1.0, 1024.0, "64,32"), p("max_iter", "Max epochs", 'i', 20.0, 5000.0, 500.0, 50.0)], "", 0),
        // unsupervised (family 1): groups, unusual rows, fewer dimensions
        al("kmeans", "k-means".into(), "Splits the rows into k groups around k centres. Fast; groups of similar size and shape. The scan compares k values.",
            vec![p("n_clusters", "Groups (k)", 'i', 2.0, 20.0, 4.0, 1.0), p("scan_max", "Compare k up to (0 = no)", 'i', 0.0, 15.0, 8.0, 1.0)], "", 1),
        al("gmm", t("Gaussian mixture"), "Groups as overlapping bell curves: each row gets the probability of belonging to each group. Suits market regimes.",
            vec![p("n_clusters", "Groups", 'i', 2.0, 20.0, 3.0, 1.0), c("covariance", "Shape", "full", &["full", "diag", "tied", "spherical"])], "", 1),
        al("agglomerative", t("Hierarchical"), "Merges the closest rows step by step until k groups remain. Latest 8,000 rows at most.",
            vec![p("n_clusters", "Groups", 'i', 2.0, 20.0, 4.0, 1.0), c("linkage", "Linkage", "ward", &["ward", "complete", "average", "single"])], "", 1),
        al("dbscan", "DBSCAN".into(), "Groups dense areas and leaves isolated rows aside as noise; finds the number of groups itself.",
            vec![p("eps", "Radius (in standard deviations)", 'd', 0.05, 20.0, 1.5, 0.1), p("min_samples", "Min rows per group", 'i', 2.0, 500.0, 10.0, 1.0)], "", 1),
        al("isolation_forest", "Isolation forest".into(), "Flags the rows that random splits isolate fastest: the unusual days.",
            vec![contamination(), p("n_estimators", "Trees", 'i', 50.0, 2000.0, 300.0, 50.0)], "", 1),
        al("lof", t("Local outlier factor"), "Flags the rows that sit in an emptier area than their neighbours.",
            vec![p("n_neighbors", "Neighbours", 'i', 5.0, 500.0, 20.0, 1.0), contamination()], "", 1),
        al("pca", t("Principal components (PCA)"), "Sums up many features in a few independent axes, and says what each axis is made of.",
            vec![p("n_components", "Components", 'i', 1.0, 20.0, 3.0, 1.0)], "", 1),
        al("tsne", "t-SNE".into(), "Draws a map where similar rows sit close together. For looking, not for measuring. Latest 5,000 rows at most.",
            vec![p("perplexity", "Perplexity", 'd', 5.0, 100.0, 30.0, 5.0)], "", 1),
        // semi-supervised (family 2): few labels kept, the rest of the training rows unlabelled
        al("self_training", t("Self-training"), "A model learns from the labels it has, labels the rows it is surest of, and learns again with them.",
            vec![share(), c("base", "Model", "gradient_boosting", &["gradient_boosting", "random_forest", "logistic"]),
                 p("threshold", "Confidence to self-label", 'd', 0.5, 0.99, 0.8, 0.05), p("max_iter", "Rounds", 'i', 1.0, 50.0, 10.0, 1.0)], "", 2),
        al("label_spreading", t("Label spreading"), "Labels spread to the nearest unlabelled rows through a graph of neighbours, softly (a label may be revised).",
            vec![share(), p("n_neighbors", "Neighbours", 'i', 2.0, 100.0, 10.0, 1.0), p("alpha", "Softness (0 = keep given labels)", 'd', 0.0, 0.99, 0.2, 0.05)], "", 2),
        al("label_propagation", t("Label propagation"), "Like label spreading, but the given labels never change.",
            vec![share(), p("n_neighbors", "Neighbours", 'i', 2.0, 100.0, 10.0, 1.0)], "", 2),
        // self-supervised (family 3): PyTorch, windows of rows, no target
        al("masked_autoencoder", t("Masked autoencoder"), "Hides values at random in a window of rows and learns to rebuild them. Its rebuild error also flags unusual windows.",
            vec![window(), emb(), epochs(), slr(), p("mask_ratio", "Share hidden", 'd', 0.05, 0.9, 0.3, 0.05)], "torch", 3),
        al("contrastive", t("Contrastive (SimCLR)"), "Two noisy copies of the same window must land close together, and apart from other windows.",
            vec![window(), emb(), epochs(), slr(), p("noise", "Noise", 'd', 0.0, 1.0, 0.1, 0.05), p("temperature", "Temperature", 'd', 0.05, 1.0, 0.2, 0.05)], "torch", 3),
        al("next_step", t("Next step"), "Learns to predict the next row from the window before it. Its error flags windows that did not go as usual.",
            vec![window(), emb(), epochs(), slr()], "torch", 3),
        // reinforcement (family 4): an agent trades the price column on a simulation (no order anywhere)
        al("q_learning", t("Q-learning (table)"), "Keeps a table of what each action is worth in each situation (the first 4 features cut into bins). Simple and readable; no PyTorch.",
            vec![p("episodes", "Episodes (passes over the training rows)", 'i', 1.0, 500.0, 50.0, 5.0), p("bins", "Bins per feature", 'i', 2.0, 5.0, 3.0, 1.0),
                 p("alpha", "Learning rate", 'd', 0.01, 1.0, 0.1, 0.05), gamma(), cost(), positions()], "", 4),
        al("dqn", t("Deep Q-network (DQN)"), "A neural network estimates what each action is worth, learning from a memory of past steps (double DQN).",
            vec![p("episodes", "Episodes (passes over the training rows)", 'i', 1.0, 200.0, 15.0, 1.0), slr(), gamma(), cost(), positions()], "torch", 4),
        al("a2c", t("Actor-critic (A2C)"), "One network chooses the action (actor), another judges the situation (critic); learns its strategy directly.",
            vec![p("episodes", "Episodes (passes over the training rows)", 'i', 1.0, 500.0, 20.0, 5.0), slr(),
                 p("entropy", "Exploration (entropy)", 'd', 0.0, 0.2, 0.01, 0.005), gamma(), cost(), positions()], "torch", 4),
    ]
}

pub fn algos_for(family: i32) -> Vec<Algo> {
    algos().into_iter().filter(|a| a.family == family).collect()
}
/// Empty id when unknown.
pub fn algo_by_id(id: &str) -> Algo {
    algos().into_iter().find(|a| a.id == id).unwrap_or_default()
}
const FAMILIES: [&str; 5] = ["supervised", "unsupervised", "semi_supervised", "self_supervised", "reinforcement"];
/// "supervised" … "reinforcement" (the trainer's names)
pub fn family_id(family: i32) -> String {
    if (0..5).contains(&family) {
        FAMILIES[family as usize].into()
    } else {
        String::new()
    }
}
/// -1 when unknown
pub fn family_of(id: &str) -> i32 {
    FAMILIES.iter().position(|f| *f == id).map(|i| i as i32).unwrap_or(-1)
}
