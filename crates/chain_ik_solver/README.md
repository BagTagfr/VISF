# chain_ik_solver

Bibliothèque Rust sans moteur, avec glam, serde et toml. Depuis la racine du dossier extrait, lancer `cargo test --locked --manifest-path crates/chain_ik_solver/Cargo.toml`.

## Intégration

```rust
use chain_ik_solver::{Input, Solver, Vec3};

let mut solver = Solver::default();
let mut input = Input {
    entrance: Vec3::new(0.14, 0.006, 0.0),
    ..Input::default()
};
solver.step(0.0, input);
input.entrance.x -= 0.002;
solver.step(0.03723, input);
let pose = solver.transforms().unwrap();
let weights = solver.cached_outputs();
assert_eq!(pose.len(), 6);
assert!(weights.primary_open > 0.0);
```

Le repère monde est Z-up en mètres. Les rotations sont des quaternions xyzw. Le +X local de la base donne la direction au repos et celui du canal pointe vers l'intérieur. Le canal est un demi-cylindre infini dans la direction axiale, avec une section circulaire complète. Fournir les accélérations monde de la base, hors gravité. Garder les coordonnées près de l'origine pour préserver la précision des positions f32.

Les six indicateurs de validité sont fournis par l'hôte. Une perte même partielle invalide la pose, vide le cache et remet l'horloge à zéro. Le retour des six joints initialise la chaîne depuis la base. Les cinq joints porteurs ont chacun un ressort, le sixième hérite de l'orientation du dernier segment par transport parallèle. Transform48 suit les champs C demandés et occupe 32 octets. Un tampon externe de pas 48 nécessite une adaptation par l'hôte.

## Temps et réglages

Une simulation possède un seul écrivain. Les appels à cached_outputs empruntent le même cache jusqu'au prochain step. Pour plusieurs threads, publier une copie de ScalarOutputs après chaque pas. Aucun accès disque dans step. Le fichier config.toml est incorporé à la compilation. Appeler `solver.reload("config.toml")?` sur notification de changement ou `solver.configure(texte)?` pour recharger en mémoire. Un fichier invalide laisse la configuration active intacte. Les changements prennent effet au prochain sous-pas.

Les durées positives finies sont plafonnées à 50 ms, l'excédent est abandonné. Le reste est accumulé à 240 Hz. Fournir un premier échantillon à dt nul pour interpoler dès la première frame. Les tests comparent 2 400 sous-pas à 25, 26,7, 60 et 144 Hz. À entrées constantes, les résultats sont identiques bit à bit sur le même exécutable. Pour la translation testée, les seuils sont 10 µm par joint et 0,0001 par poids. Des trajectoires arbitraires échantillonnées différemment ou des pertes de temps dues au plafond peuvent produire des écarts.

## Modèle

Les ressorts angulaires utilisent Euler implicite et une saturation conique en tanh. omega_0 est en rad/s, zeta est le taux d'amortissement, cone_rad est en radians. La pose libre évolue indépendamment du contact. Le solveur applique ensuite 12 itérations XPBD à masses unitaires avec une spline d'Hermite vers l'axe. La reconstruction finale privilégie les longueurs. Le guidage est souple et ne garantit pas l'absence de pénétration des parois. Les rayons et paramètres dynamiques par défaut sont des valeurs initiales à calibrer.

L'engagement dépend de la profondeur et du recouvrement radial de la pose libre. Les autres mesures utilisent la pose projetée. La profondeur signée est la projection de la pointe par rapport à l'entrée. Sa dérivée inclut le mouvement du canal. Le rayon est interpolé au franchissement du plan le plus proche de la pointe le long de la chaîne, ou au point le plus proche du plan hors contact. L'incidence utilise la tangente lissée.

Chaque courbe règle un gain et un exposant appliqués au signal normalisé avant pondération par l'engagement. Les trois poids auxiliaires sont décalés en profondeur. response_s règle la constante de temps du filtre exponentiel et fade_m la largeur de transition.
