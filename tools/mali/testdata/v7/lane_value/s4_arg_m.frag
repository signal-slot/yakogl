precision mediump float;
precision mediump int;
uniform highp vec4 d;
uniform float k;
uniform float q;
struct S { float q; vec4 p; };
float use(float a, float b) { return a * b; }
void main() {
    float r = 0.0;
    S s; s.p = d; s.q = k;
    r = use(s.p.x = k, d.w);
    gl_FragColor = vec4(r, vec3(s.p.x, s.p.y, s.p.z));
}
