precision mediump float; uniform sampler2D s; uniform sampler2D s1; uniform float u;
varying highp vec2 v_uv; varying vec2 v_st; varying vec3 v_n; varying vec3 v_t;
void main() {
 float c = texture2D(s, v_uv).x; float dx = texture2D(s1, v_uv + vec2(0.125, 0.0)).x - c; gl_FragColor = vec4(v_n - 13.0 * dx * v_t, 1.0); }
