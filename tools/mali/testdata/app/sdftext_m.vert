attribute vec4 a_rect;
uniform mat4 u_mvp;
uniform vec2 u_atlas;
varying vec2 v_uv;
void main() {
    v_uv = a_rect.zw / u_atlas;
    gl_Position = u_mvp * vec4(a_rect.xy, 0.0, 1.0);
}
