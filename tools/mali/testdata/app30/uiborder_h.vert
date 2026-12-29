attribute vec2 a_pos;
attribute vec4 a_color;
uniform vec2 u_screen;
uniform vec4 u_rect;
varying vec2 v_local;
varying vec4 v_color;
void main() {
    v_local = a_pos - u_rect.xy;
    v_color = vec4(a_color.rgb * a_color.a, a_color.a);
    vec2 ndc = a_pos / u_screen * 2.0 - 1.0;
    gl_Position = vec4(ndc.x, -ndc.y, 0.0, 1.0);
}
