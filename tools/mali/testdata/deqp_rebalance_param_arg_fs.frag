precision highp float;
varying vec4 v0;
float two(float x) { return x * x; }
void main()
{
    gl_FragColor = vec4(two(v0.x + v0.y + v0.z + v0.w));
}
