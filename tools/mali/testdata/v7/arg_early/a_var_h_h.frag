precision highp float;
uniform highp vec4 d;
uniform float k;
uniform float q;
float G[2];
float k2;
int n;
void main() {
    float r = 0.0;
    G[0] = d.x; G[1] = d.y; vec2 t = vec2(G[0], G[1]); r = t.x * d.z + t.y;
    gl_FragColor = vec4(r);
}
