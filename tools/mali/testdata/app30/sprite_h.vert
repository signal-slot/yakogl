attribute vec2 a_pos;
attribute vec2 a_uv;
uniform mat4 u_proj;
uniform vec4 u_place;
uniform int u_frame;
uniform vec2 u_grid;
varying vec2 v_uv;
void main() {
    float f = float(u_frame);
    float column = mod(f, u_grid.x);
    float row = floor(f / u_grid.x);
    v_uv = (a_uv + vec2(column, row)) / u_grid;
    gl_Position = u_proj * vec4(a_pos * u_place.zw + u_place.xy, 0.0, 1.0);
}
