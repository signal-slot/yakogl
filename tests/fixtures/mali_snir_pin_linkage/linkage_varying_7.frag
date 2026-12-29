uniform bool u_false;

varying mediump float var;
void main()
{
    if (u_false)
        gl_FragColor = vec4(var);
    else
        gl_FragColor = vec4(1.0);
}
