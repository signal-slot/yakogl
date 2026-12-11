precision mediump int;
varying mediump vec3 var[4];

void main()
{
    mediump vec3 res = vec3(0.0);
    res += var[0];
    res += var[1];
    res += var[2];
    res += var[3];
    gl_FragColor = vec4(res, 1.0);
}
