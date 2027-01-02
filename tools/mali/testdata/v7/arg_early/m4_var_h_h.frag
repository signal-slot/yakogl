precision highp float;
uniform highp vec4 d;
uniform float k;
uniform float q;
mat4 G;
float k2;
int n;
void main() {
    float r = 0.0;
    G = mat4(d.x, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, d.y, 0.0, 1.0); mat4 t = G; G[0].x = k; r = t[0].x * d.z + t[3].y;
    gl_FragColor = vec4(r);
}
