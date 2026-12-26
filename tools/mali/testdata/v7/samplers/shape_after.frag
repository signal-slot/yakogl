/* structures of values and samplers between plain samplers, one structure's sampler unread: a shape written for this set */
precision mediump float;
varying vec2 v_uv;
struct S { vec4 k; sampler2D a; };
uniform sampler2D u_first;
uniform S u_read;
uniform S u_unread;
uniform sampler2D u_last;
void main() { gl_FragColor = texture2D(u_first, v_uv) * u_unread.k + texture2D(u_read.a, v_uv) + texture2D(u_last, v_uv) * u_read.k; }
