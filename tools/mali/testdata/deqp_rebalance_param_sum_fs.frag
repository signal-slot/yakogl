precision highp float;
varying vec4 v0;
float sum(vec4 v) { return (v.x + v.y + v.z + v.w); }
void main()
{
    gl_FragColor = vec4(sum(v0 + v0.wzyx));
}
