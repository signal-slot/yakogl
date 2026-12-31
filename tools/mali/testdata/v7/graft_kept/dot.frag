precision highp float;
varying highp vec4 v;
uniform vec4 u[3];
uniform int n;
uniform bool q;
void main() {
    float r = dot(v.x, u[n].x) * float(q ? 1.0 : 0.5);
    gl_FragColor = vec4(r, 0.5, 0.5, 0.5);
}
