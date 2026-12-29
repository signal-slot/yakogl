precision mediump int;
varying mediump vec4 var[4];

void main()
{
    mediump vec4 res = vec4(0.0);
    for (int i = 0; i < 4; i++)
        res += var[i];
    gl_FragColor = vec4(res);
}
