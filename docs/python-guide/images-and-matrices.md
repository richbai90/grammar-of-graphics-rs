# Images, rasters, and matrices

`gog` supports four distinct ways to work with gridded data and images:

| Method | Best for |
|---|---|
| `geom_raster()` | Grayscale 2-D arrays (`imshow`-style), true-color 3-D RGB/RGBA images, or gapless tabular heatmaps |
| `geom_tile()` | Tabular heatmaps with small gaps between cells (`width=0.9` default) |
| `geom_matrix()` | Confusion matrices, correlation matrices, and annotated grids with auto-contrast cell labels |
| `geom_image()` / `annotate_image()` | Plotting image stamps per row or placing a background image under data layers |

## `geom_raster()`: `imshow`-style arrays and heatmaps

### 2-D grayscale / scalar arrays

Pass a 2-D NumPy array to `ggplot()` and chain `.geom_raster()`. Like `matplotlib.pyplot.imshow`, row 0 is placed at the top by default (`origin="upper"`), pixel axes are pinned with zero padding, and values map to the `fill` scale:

```python
import numpy as np
from gog import ggplot
from gog.colors import continuous

img = np.linspace(0, 1, 100 * 120).reshape(100, 120)

(
    ggplot(img)
    .geom_raster()
    .scale_fill_scheme(continuous.viridis)
    .save("grayscale.png")
)
```

Use `origin="lower"` to place row 0 at the bottom:

```python
ggplot().geom_raster(image=img, origin="lower")
```

![2-D grayscale array rendered with geom_raster](../assets/tour_raster_matrix.svg)

### 3-D true-color RGB / RGBA images

Pass a 3-D array of shape `(H, W, 3)` or `(H, W, 4)` via `image=`:

```python
rgb = np.zeros((64, 64, 3), dtype=np.uint8)
rgb[:, :, 0] = 220  # red channel

ggplot().geom_raster(image=rgb).save("rgb.png")
```

- Floating-point arrays are interpreted in `[0.0, 1.0]`.
- Integer arrays are interpreted in `[0, 255]`.
- Channels are read as RGB(A) directly; if your image comes from OpenCV (`cv2`), convert BGR to RGB first (`img[:, :, ::-1]`).

![True-color RGB array rendered with geom_raster](../assets/tour_raster_image.svg)

### Tabular rasters and tiles

When your grid lives in a table with `x`, `y`, and `fill` columns:

```python
ggplot(grid_df, aes(x="col", y="row", fill="value")).geom_raster()
ggplot(grid_df, aes(x="col", y="row", fill="value")).geom_tile(width=0.85)
```

## `geom_matrix()`: correlation and confusion matrices

`geom_matrix()` draws contiguous full-slot cells with rows on `y` and columns on `x`, and supports automatic cell labels that choose light or dark text for contrast against each cell's fill color and shrink to fit dense grids.

```python
import numpy as np
from gog import ggplot, aes, after_stat
from gog.colors import divergent

corr = np.array([
    [1.00, 0.42, -0.18],
    [0.42, 1.00,  0.65],
    [-0.18, 0.65, 1.00],
])

# Annotate cells with raw values
(
    ggplot(corr)
    .geom_matrix(labels=True)
    .scale_fill_scheme(divergent.RdBu)
    .scale_fill_continuous(limits=(-1.0, 1.0))
)

# Annotate cells as percentages (0.075 -> "7.5%")
ggplot(confusion_probs).geom_matrix(labels="percent")

# Explicit tabular form using after_stat("percent")
(
    ggplot(df, aes(x="predicted", y="actual", fill="rate", label=after_stat("percent")))
    .geom_matrix()
)
```

![Correlation matrix with auto-contrast percentage labels](../assets/tour_matrix_correlation.svg)

## `geom_image()`: per-row image stamps

Draw one image centered at each `(x, y)` row. Map `image=` to a column of file paths, or pass a constant `image_path=`. `size=` sets the stamp width in pixels (default `48`; height preserves aspect ratio):

```python
ggplot(df, aes(x="x", y="y")).geom_image(image_path="marker.png", size=32)
```

## `annotate_image()`: background images

Stretch a single encoded image (file path or raw PNG/JPEG/GIF/BMP `bytes`) across a data-space rectangle underneath all layers in every panel:

```python
(
    ggplot(df, aes(x="lon", y="lat"))
    .annotate_image("basemap.png", xmin=-10.0, xmax=10.0, ymin=40.0, ymax=55.0)
    .geom_point(color=(220, 40, 40), size=4)
)
```
