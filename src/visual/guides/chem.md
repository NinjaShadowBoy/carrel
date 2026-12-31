# Visual Guide: chem (.fig.json, Tier B)
Best for: organic/inorganic molecules (SMILES) and chemical reaction schemes.
Validate: carrel render diagrams/<name>.fig.json  ->  validates SMILES and prints VALID
          (browser renders lazily via SmilesDrawer and caches <name>.svg).

Layouts (spec.layout):
  molecule  {"smiles": "CC(=O)Oc1ccccc1C(=O)O", "name?": {"en":"Aspirin","fr":"Aspirine"}, "formula?": "C9H8O4"}
  reaction  {"reactants": [{"smiles":"...", "name?":{...}, "coeff?": 2}],
             "products":  [{"smiles":"...", "name?":{...}}],
             "arrow": {"style": "forward | equilibrium | resonance | retrosynthesis",
                       "above?": {"en":"H2SO4, heat","fr":"H2SO4, chaleur"},
                       "below?": {"en":"- H2O","fr":"- H2O"}}}

Example (esterification reaction):
  {
    "version": 1, "engine": "chem",
    "title": {"en": "Fischer esterification", "fr": "Estérification de Fischer"},
    "spec": {
      "layout": "reaction",
      "reactants": [
        {"smiles": "CC(=O)O", "name": {"en": "Acetic acid", "fr": "Acide acétique"}},
        {"smiles": "CCO", "name": {"en": "Ethanol", "fr": "Éthanol"}}
      ],
      "arrow": {
        "style": "equilibrium",
        "above": {"en": "$H^+$", "fr": "$H^+$"}
      },
      "products": [
        {"smiles": "CC(=O)OCC", "name": {"en": "Ethyl acetate", "fr": "Acétate d'éthyle"}},
        {"smiles": "O", "name": {"en": "Water", "fr": "Eau"}}
      ]
    }
  }
