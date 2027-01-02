precision mediump float; varying highp vec4 vh; uniform highp vec4 uh; uniform highp vec4 uk;
float h(float x) { return x * uh.z; }
float g(float x) { return x * 2.0; }
void main() { float t = vh.x; t = h(t); t = h(t); t = h(t); t = h(t); t = h(t); float s; s = vh.x + vh.y + vh.z + vh.w + uh.x + uh.y; float q0 = vh.x * uk.x; float q1 = vh.y * uk.y; float q2 = vh.z * uk.z; float r = g(vh.w); gl_FragColor = vec4(s * r, r + s, t, q0 + q1 + q2); }
