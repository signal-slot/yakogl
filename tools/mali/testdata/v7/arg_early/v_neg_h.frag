precision highp float;
uniform highp vec4 d;
uniform float k;
uniform float q;
vec4 G;
float k2;
int n;
void main() {
    float r = 0.0;
    G = vec4(d.x, d.y, 0.0, 1.0); vec4 t = G; r = -t.x * d.z - t.y;
    gl_FragColor = vec4(r);
}
