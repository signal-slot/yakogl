precision mediump int;
varying mediump vec2 var[4];

void main()
{
    mediump vec2 res = vec2(0.0);
    for (int i = 0; i < 4; i++)
        res += var[i];
    gl_FragColor = vec4(res, 0.0, 1.0);
}
