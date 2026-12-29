attribute vec4 a_pos; attribute vec2 a_uv; attribute vec3 a_n; attribute vec3 a_t;
varying vec2 v_uv; varying vec2 v_st; varying vec3 v_n; varying vec3 v_t;
void main() { v_uv = a_uv; v_st = a_pos.xy; v_n = a_n; v_t = a_t; gl_Position = a_pos; }
