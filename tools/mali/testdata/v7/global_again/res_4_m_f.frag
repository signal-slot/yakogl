precision mediump float; varying highp vec4 vh; uniform mat4 um;
mat4 z = mat4(0.25, 0.625, 1.0, 1.375, 1.75, 0.125, 0.5, 0.875, 1.25, 1.625, 2.0, 0.375, 0.75, 1.125, 1.5, 1.875);
float f(float x) { z = mat4(0.75, 1.125, 1.5, 1.875, 0.25, 0.625, 1.0, 1.375, 1.75, 0.125, 0.5, 0.875, 1.25, 1.625, 2.0, 0.375); return x * 0.5; }
void main() { float q = f(vh.x); gl_FragColor = z[0] + z[1] + vec4(q); }
