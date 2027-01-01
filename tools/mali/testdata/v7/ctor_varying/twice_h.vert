attribute highp vec4 a_pos; attribute highp vec2 a_uv;
varying mediump vec2 w;
void main() { w = a_uv;  gl_Position = a_pos; }
