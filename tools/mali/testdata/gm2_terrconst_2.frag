precision highp float;
varying vec4 x;
void main(void)
{
    const float K = 3.0;
    const vec2 E = vec2(5.0 / K, 9.0 / 5.0);
    gl_FragColor = vec4(x.xy * E, x.zw);
}
