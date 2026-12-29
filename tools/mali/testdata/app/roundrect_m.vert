attribute vec2 a_pos;
uniform vec2 u_half;
varying vec2 v_uv;
void main() {
    v_uv = a_pos * u_half;
    gl_Position = vec4(a_pos, 0.0, 1.0);
}
