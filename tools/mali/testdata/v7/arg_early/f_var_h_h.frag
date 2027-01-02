precision highp float;
uniform highp vec4 d;
uniform float k;
uniform float q;
float G;
float k2;
int n;
void main() {
    float r = 0.0;
    G = d.x; float t = G; G = k; r = t * d.z + t;
    gl_FragColor = vec4(r);
}
