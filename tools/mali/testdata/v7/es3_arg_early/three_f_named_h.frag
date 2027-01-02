#version 300 es
precision highp float;
precision highp int;
out highp vec4 o;
uniform highp vec4 d;
uniform float k;
uniform float q;
float A; float B; float C; 
float h() { A = k; B = k + 1.0; C = k + 2.0; return d.z; }
float use(float a, float b, float c, float y) { return (a * b + c) * y; }
void main() {
    float r = 0.0;
    A = d.x; B = d.y; C = d.w; r = use(A, B, C, h());
    o = vec4(r);
}
