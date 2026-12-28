attribute vec3 a_pos;
attribute vec2 a_uv;
uniform mat4 u_mvp;
varying vec4 v_clip;
varying vec2 v_uv;
void main() {
    vec4 c = u_mvp * vec4(a_pos, 1.0);
    v_clip = c;
    v_uv = a_uv;
    gl_Position = c;
}
