precision mediump float;
varying vec4 x;
void main(void)
{
    vec3 c = floor(x.xyz + dot(x.xyz, vec3(0.25)));
    gl_FragColor = vec4(c, x.w);
}
