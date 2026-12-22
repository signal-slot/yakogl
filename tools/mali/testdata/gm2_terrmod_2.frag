precision mediump float;
varying vec4 x;
void main(void)
{
    vec3 i = floor(x.xyz * 7.0);
    i = mod(i, 289.0);
    gl_FragColor = vec4(i, 1.0);
}
